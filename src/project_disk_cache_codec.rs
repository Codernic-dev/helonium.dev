// SPDX-License-Identifier: Apache-2.0

use crate::jit_disk_cache_auth::{compute_frame_mac, verify_frame_mac};
use crate::dce::TreeShakeReport;
use crate::oracle::{FileAuditRow, OracleCounts, OracleLimits, OracleReport};
use crate::span::FileRole;

const BUILD_MAGIC: &[u8; 8] = b"HELOPRJ2";
pub const FORMAT_VERSION: u32 = 3;
const FRAME_HEADER_LEN: usize = 8 + 4 + 4 + 32;

pub struct CachedProjectBuild {
    pub payload: Vec<u8>,
    pub uses_rt: bool,
    pub lines: usize,
    pub func_count: usize,
    pub tree_shake: TreeShakeReport,
    pub project_name: String,
    pub report: OracleReport,
}

pub(crate) struct Cursor<'a>(pub(crate) &'a [u8]);

impl<'a> Cursor<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n { return None; }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    pub(crate) fn usize(&mut self) -> Option<usize> { usize::try_from(self.u64()?).ok() }
    pub(crate) fn str(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        std::str::from_utf8(self.take(len)?).ok().map(str::to_string)
    }
    pub(crate) fn bytes(&mut self) -> Option<Vec<u8>> {
        let len = self.u32()? as usize;
        Some(self.take(len)?.to_vec())
    }
    pub(crate) fn hash32(&mut self) -> Option<[u8; 32]> { self.take(32)?.try_into().ok() }
}

pub(crate) fn put_u32(out: &mut Vec<u8>, v: u32) { out.extend_from_slice(&v.to_le_bytes()); }
pub(crate) fn put_u64(out: &mut Vec<u8>, v: u64) { out.extend_from_slice(&v.to_le_bytes()); }

pub(crate) fn put_str(out: &mut Vec<u8>, s: &str) -> Option<()> {
    put_u32(out, u32::try_from(s.len()).ok()?);
    out.extend_from_slice(s.as_bytes());
    Some(())
}

pub(crate) fn put_bytes(out: &mut Vec<u8>, b: &[u8]) -> Option<()> {
    put_u32(out, u32::try_from(b.len()).ok()?);
    out.extend_from_slice(b);
    Some(())
}

fn role_to_u8(role: FileRole) -> u8 {
    match role {
        FileRole::Prod => 0, FileRole::Domain => 1, FileRole::Port => 2,
        FileRole::Adapter => 3, FileRole::Main => 4, FileRole::Test => 6,
        FileRole::UnitTest => 7, FileRole::IntegTest => 8, FileRole::E2eTest => 9,
        FileRole::TestUnit => 10, FileRole::TestInteg => 11, FileRole::TestE2e => 12,
        FileRole::ExternalPkg => 13, FileRole::Synthetic => 14, FileRole::UiShared => 15,
        FileRole::UiEntity => 16, FileRole::UiFeature => 17, FileRole::UiWidget => 18,
        FileRole::UiPage => 19, FileRole::UiApp => 20, _ => 5,
    }
}

fn u8_to_role(v: u8) -> Option<FileRole> {
    Some(match v {
        0 | 5 => FileRole::Prod, 1 => FileRole::Domain, 2 => FileRole::Port,
        3 => FileRole::Adapter, 4 => FileRole::Main, 6 => FileRole::Test,
        7 => FileRole::UnitTest, 8 => FileRole::IntegTest, 9 => FileRole::E2eTest,
        10 => FileRole::TestUnit, 11 => FileRole::TestInteg, 12 => FileRole::TestE2e,
        13 => FileRole::ExternalPkg, 14 => FileRole::Synthetic, 15 => FileRole::UiShared,
        16 => FileRole::UiEntity, 17 => FileRole::UiFeature, 18 => FileRole::UiWidget,
        19 => FileRole::UiPage, 20 => FileRole::UiApp, _ => return None,
    })
}

pub(crate) fn frame_encode(magic: &[u8; 8], body: &[u8], key: &[u8; 32]) -> Option<Vec<u8>> {
    let len_u32 = u32::try_from(body.len()).ok()?;
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + body.len());
    out.extend_from_slice(magic);
    put_u32(&mut out, FORMAT_VERSION);
    put_u32(&mut out, len_u32);
    let mac = compute_frame_mac(key, &out[..16], body);
    out.extend_from_slice(&mac);
    out.extend_from_slice(body);
    Some(out)
}

pub(crate) fn frame_decode<'a>(magic: &[u8; 8], raw: &'a [u8], key: &[u8; 32]) -> Option<&'a [u8]> {
    if raw.len() < FRAME_HEADER_LEN || &raw[..8] != magic { return None; }
    let ver = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let len = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as usize;
    if ver != FORMAT_VERSION || FRAME_HEADER_LEN.checked_add(len) != Some(raw.len()) { return None; }
    let body = &raw[FRAME_HEADER_LEN..];
    if !verify_frame_mac(key, &raw[..16], body, &raw[16..48]) { return None; }
    Some(body)
}

pub fn encode_build(build: &CachedProjectBuild, key: &[u8; 32]) -> Option<Vec<u8>> {
    let mut body = Vec::with_capacity(build.payload.len() + 256);
    body.push(u8::from(build.uses_rt));
    put_u64(&mut body, build.lines as u64);
    put_u64(&mut body, build.func_count as u64);
    let ts = &build.tree_shake;
    put_u64(&mut body, ts.total_funcs_before as u64);
    put_u64(&mut body, ts.kept_funcs as u64);
    put_u64(&mut body, ts.total_rodata_bytes_before as u64);
    put_u64(&mut body, ts.kept_rodata_bytes as u64);
    put_u32(&mut body, ts.rt_mask);
    put_str(&mut body, &build.project_name)?;
    put_str(&mut body, &build.report.project_name)?;
    let lim = &build.report.limits;
    for v in [lim.total_lines, lim.max_file_lines_seen, lim.max_fn_lines_seen,
        lim.max_nesting_seen, lim.max_complexity_seen, lim.file_line_budget, lim.fn_line_budget] {
        put_u64(&mut body, v as u64);
    }
    let cnt = &build.report.counts;
    for v in [cnt.port_count, cnt.service_count, cnt.pure_fn_count, cnt.contract_count,
        cnt.test_count, cnt.proven_contracts, cnt.elided_bounds_checks] {
        put_u64(&mut body, v as u64);
    }
    put_u32(&mut body, u32::try_from(build.report.files.len()).ok()?);
    for f in &build.report.files {
        put_str(&mut body, &f.display_name)?;
        body.push(role_to_u8(f.role));
        put_u64(&mut body, f.lines as u64);
        put_u64(&mut body, f.max_fn_lines as u64);
        put_u64(&mut body, f.fn_count as u64);
    }
    put_bytes(&mut body, &build.payload)?;
    frame_encode(BUILD_MAGIC, &body, key)
}

pub fn decode_build(raw: &[u8], key: &[u8; 32]) -> Option<CachedProjectBuild> {
    let mut cur = Cursor(frame_decode(BUILD_MAGIC, raw, key)?);
    let uses_rt = cur.u8()? != 0;
    let lines = cur.usize()?;
    let func_count = cur.usize()?;
    let tree_shake = TreeShakeReport {
        total_funcs_before: cur.usize()?, kept_funcs: cur.usize()?,
        total_rodata_bytes_before: cur.usize()?, kept_rodata_bytes: cur.usize()?,
        rt_mask: cur.u32()?,
    };
    let project_name = cur.str()?;
    let report_name = cur.str()?;
    let limits = OracleLimits {
        total_lines: cur.usize()?, max_file_lines_seen: cur.usize()?,
        max_fn_lines_seen: cur.usize()?, max_nesting_seen: cur.usize()?,
        max_complexity_seen: cur.usize()?, file_line_budget: cur.usize()?,
        fn_line_budget: cur.usize()?,
    };
    let counts = OracleCounts {
        port_count: cur.usize()?, service_count: cur.usize()?, pure_fn_count: cur.usize()?,
        contract_count: cur.usize()?, test_count: cur.usize()?, proven_contracts: cur.usize()?,
        elided_bounds_checks: cur.usize()?, ..Default::default()
    };
    let file_count = cur.u32()? as usize;
    let mut files = Vec::with_capacity(file_count.min(4096));
    for _ in 0..file_count {
        files.push(FileAuditRow {
            display_name: cur.str()?, role: u8_to_role(cur.u8()?)?,
            lines: cur.usize()?, max_fn_lines: cur.usize()?, fn_count: cur.usize()?,
        });
    }
    let payload = cur.bytes()?;
    if !cur.0.is_empty() { return None; }
    let report = OracleReport { project_name: report_name, files, limits, counts };
    Some(CachedProjectBuild { payload, uses_rt, lines, func_count, tree_shake, project_name, report })
}
