// SPDX-License-Identifier: Apache-2.0

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuIsaFeatures {
    pub avx2: bool,
    pub avx512f: bool,
    pub neon: bool,
    pub dotprod: bool,
    pub label: &'static str,
}

fn probe_cpu_features() -> CpuIsaFeatures {
    #[cfg(target_arch = "x86_64")]
    {
        let avx512f = std::arch::is_x86_feature_detected!("avx512f");
        let avx2 = std::arch::is_x86_feature_detected!("avx2");
        let label = if avx512f {
            "x86_64-avx512f"
        } else if avx2 {
            "x86_64-avx2"
        } else {
            "x86_64-sse2"
        };
        CpuIsaFeatures { avx2, avx512f, neon: false, dotprod: false, label }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let dotprod = std::arch::is_aarch64_feature_detected!("dotprod");
        let neon = std::arch::is_aarch64_feature_detected!("neon");
        let label = if dotprod {
            "aarch64-neon-dotprod"
        } else if neon {
            "aarch64-neon"
        } else {
            "aarch64-scalar"
        };
        CpuIsaFeatures { avx2: false, avx512f: false, neon, dotprod, label }
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        CpuIsaFeatures { avx2: false, avx512f: false, neon: false, dotprod: false, label: "portable-scalar" }
    }
}

pub fn cpu_features() -> &'static CpuIsaFeatures {
    static FEATS: OnceLock<CpuIsaFeatures> = OnceLock::new();
    FEATS.get_or_init(probe_cpu_features)
}
