// SPDX-License-Identifier: Apache-2.0

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct TypeId(pub u32);

impl TypeId {
    pub const UNIT: TypeId = TypeId(0);
    pub const I64: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const STR: TypeId = TypeId(3);
    pub const NEVER: TypeId = TypeId(4);
    pub const ERROR: TypeId = TypeId(5);
}

impl TypeId {
    pub const DB: TypeId = TypeId(6);
    pub const ROWS: TypeId = TypeId(7);
    pub const JSON: TypeId = TypeId(8);
    pub const SERVER: TypeId = TypeId(9);
    pub const REQUEST: TypeId = TypeId(10);
    pub const HTTP_RESP: TypeId = TypeId(11);
}

impl TypeId {
    pub const VEC_I64: TypeId = TypeId(12);
    pub const VEC_BOOL: TypeId = TypeId(13);
    pub const VEC_STR: TypeId = TypeId(14);
}

impl TypeId {
    pub const TASK_I64: TypeId = TypeId(15);
    pub const TASK_BOOL: TypeId = TypeId(16);
    pub const TASK_STR: TypeId = TypeId(17);
    pub const TASK_UNIT: TypeId = TypeId(18);
}

impl TypeId {
    pub const CHAN_I64: TypeId = TypeId(19);
    pub const CHAN_BOOL: TypeId = TypeId(20);
    pub const CHAN_STR: TypeId = TypeId(21);
    pub const AI_MODEL: TypeId = TypeId(22);
    pub const SECRET_STR: TypeId = TypeId(23);
    pub const F64: TypeId = TypeId(24);
    pub const BYTES: TypeId = TypeId(25);
    pub const VEC_F64: TypeId = TypeId(26);
    pub const TASK_F64: TypeId = TypeId(27);
    pub const CHAN_F64: TypeId = TypeId(28);
    pub const TENSOR: TypeId = TypeId(29);
    pub const TAPE: TypeId = TypeId(30);
    pub const PDCA_TRAINER: TypeId = TypeId(31);
    pub const I8: TypeId = TypeId(32);
    pub const U8: TypeId = TypeId(33);
    pub const I32: TypeId = TypeId(34);
    pub const U32: TypeId = TypeId(35);
    pub const F32: TypeId = TypeId(36);
    pub const MMAP_REGION: TypeId = TypeId(37);
    pub const SHM_REGION: TypeId = TypeId(38);
    pub const CLOSURE: TypeId = TypeId(39);
    pub const SSE_SINK: TypeId = TypeId(40);

    #[inline]
    pub fn is_int(self) -> bool {
        matches!(self, Self::I8 | Self::U8 | Self::I32 | Self::U32 | Self::I64)
    }

    #[inline]
    pub fn is_signed_int(self) -> bool {
        matches!(self, Self::I8 | Self::I32 | Self::I64)
    }

    #[inline]
    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    #[inline]
    pub fn is_numeric(self) -> bool {
        self.is_int() || self.is_float()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct StructId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnumId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PortId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Unit,
    I64,
    F64,
    Bool,
    Str,
    Bytes,
    Never,
    Error,
    Db,
    Rows,
    Json,
    Server,
    Request,
    HttpResp,
    AiModel,
    Vec(TypeId),
    Set(TypeId),
    Map { key: TypeId, val: TypeId },
    Option(TypeId),
    Result { ok: TypeId, err: TypeId },
    Task(TypeId),
    Channel(TypeId),
    Struct(StructId),
    Enum(EnumId),
    DynPort { port_id: PortId, mutable: bool },
    Ref { mutable: bool, inner: TypeId },
    SecretStr,
    Plugin(PortId),
    Tensor,
    Tape,
    PdcaTrainer,
    I8,
    U8,
    I32,
    U32,
    F32,
    MmapRegion,
    ShmRegion,
    Slice { elem: TypeId, mutable: bool },
    Shared(TypeId),
    Mutex(TypeId),
    RwLock(TypeId),
    Fn { params: Vec<TypeId>, ret: TypeId },
    ClosureAny,
    SseSink,
}
