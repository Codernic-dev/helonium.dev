# Language Syntax & Type System (v2.0)

Helonium v2.0 combines strict Rust-inspired ownership with compact numeric primitives for neuromorphic/SIMD compute, user generics, linear OS memory handles, typed holes (`??`), Design-by-Contract (`requires` / `ensures`), and native hexagonal primitives (`port`, `service`, `inject`, `mock`).

## 1. Type System Overview

Helonium enforces strict static typing without implicit precision loss.

### Compact & Standard Scalar Primitives
- **Signed & Unsigned Integers**: `i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `i64` (default integer type), `u64`, `isize`, `usize`.
- **Floating Point**: `f32` (32-bit IEEE 754) and `f64` (64-bit IEEE 754).
- **Boolean & String**: `bool` (`true` / `false`) and `str` (UTF-8 immutable string).

### Contiguous Slices, Buffers & Linear OS Regions
- **Slices**: `&[T]` and `&mut [T]` — contiguous pointer + length slices directly lowered into native ARM64/x86_64 codegen without per-byte global locks.
- **`Bytes`**: Heap byte buffer exposing `.as_slice()`, `.as_i8_slice()`, and `.as_mut_i32_slice()` for SIMD/BitNet kernels and zero-copy plugin ABIs.
- **`MmapRegion`**: Linear read-only memory-mapped file handle opened via `sys::mmap_open(path)` (`CAP_FS`).
- **`ShmRegion`**: Linear POSIX shared-memory IPC handle opened via `sys::shm_region_create` / `sys::shm_region_open` (`CAP_SYS`).

### Structured, Opaque & Algebraic Types
- **`Secret<str>`**: Argon-sealed credential handle; printing, formatting, or JSON-serializing it is rejected at compile time (`O503`).
- **`Vec<T>`, `Map<K, V>`, `Set<T>`**: Standard linear collections.
- **`Option<T>`, `Result<T, E>`**: Algebraic presence/error types supporting `Some`, `None`, `Ok`, `Err`, and `?` early-return propagation.
- **Domain Objects**: `Json`, `Db`, `QueryRows`, `Server`, `Request`, `HttpResponse`, `SseSink`, `Channel<T>`, `Task<T>`, `Shared<T>`, `Mutex<T>`, `RwLock<T>`, `Fn(A) -> R`, `AiModel`, `Tensor`, `Tape`, `PdcaTrainer`, `Plugin`.

## 2. User Generics & Turbofish

Structs, enums, functions, and `impl` blocks support compile-time monomorphized generic type parameters:

```hl
pub struct Pair<A, B> {
    pub first: A,
    pub second: B,
}

impl<T> Pair<T, T> {
    pub fn swapped(&self) -> Pair<T, T> {
        Pair::<T, T> { first: self.second, second: self.first }
    }
}
```

## 3. Ownership, NLL & Implicit `&mut [T]` Reborrowing

Helonium checks ownership and Non-Lexical Lifetimes (NLL) at compile time:
- Moving a non-`Copy` struct transfers ownership and rejects subsequent use (`E0382`).
- Multiple `&T` immutable borrows coexist, while `&mut T` is exclusive until last use.
- **Implicit `&mut [T]` Reborrowing**: Passing a `&mut [T]` slice variable into helper calls inside loops automatically reborrows cleanly across iterations without consuming the caller's slice handle.
- **Deterministic RAII Drops**: Scope exits, `Stmt::Assign` overwrites, struct fields, RValue temporaries, and owned containers (`Vec`, `Map`, `Set`, `Bytes`, `Tensor`) emit deterministic cleanup drops automatically.

## 4. Typed Holes (`??`)

Insert `??` in expression position during iterative or AI-driven authoring. Sema emits structured diagnostic `E0901` carrying `expected_type` and every `in_scope` binding:

```hl
#[capabilities(pure)]
fn complete_me(scale: i32, offset: i32) -> i32 {
    let base: i32 = scale * 4;
    ??
}
```

## 5. Design by Contract (`requires`, `ensures`) & Static Proofs (`O403`)

Place `requires` and `ensures` **after** `-> ReturnType` and **before** `{` (or `;` inside a `port` signature). Inside `ensures`, `result` binds to the returned value:

```hl
#[capabilities(pure)]
pub fn safe_debit(balance: i64, amount: i64) -> i64
    requires balance >= amount && amount > 0
    ensures result >= 0
{
    balance - amount
}
```

Sema's static interval analysis (`O403`) tracks numeric bounds from `requires` clauses and branch conditions to prove array/slice indexing and range invariants statically at compile time, while `smt_collections` exports/verifies `QF_UFLIA` collection length/membership invariants (`.len()`, `.is_empty()`, `.contains()`, `.contains_key()`).

### Agentic Recursion Budgets (`#[budget]`)

Recursive functions that invoke `spawn` or `ai::*` must declare explicit execution bounds (`O601`/`O602`):

```hl
#[capabilities(ai)]
#[budget(tokens = 4096, fuel = 64, max_depth = 4)]
pub fn agent_step(depth: i64) -> i64 { ... }
```

## 6. Native Hexagonal Architecture: `port`, `service`, `inject`, `mock`

```hl
pub port UserRepository {
    fn find_user(&self, id: i64) -> Result<str, str>
        requires id > 0;
}

pub service UserService {
    inject repo: &UserRepository,
}

impl UserService {
    #[capabilities(stdio)]
    pub fn get_user_name(&self, id: i64) -> Result<str, str>
        requires id > 0
    {
        let name = self.repo.find_user(id)?;
        log::info("User found");
        Ok(name)
    }
}
```

Mock doubles for unit tests use `pub mock <Name> for <Port> { ... }` inside `*.mock.hl` files and automatically inherit all `requires`/`ensures` contracts declared on the port (`O402`).

## 7. Concurrency: Closures, `spawn`, `Shared`/`Mutex`/`RwLock`, `Channel<T>` & `Task<T>`

Helonium provides structured OS-thread concurrency with compile-time `Send` safety (`E0597` rejects stack `&` captures or non-`Send` values crossing thread boundaries; `service` structs holding `&Port` inject fields support `Send` `DynPort` boxing across `spawn` and `serve_workers`):

- **First-Class Closures (`Fn(...) -> R`)**: `|x: i64| -> i64 { ... }` and `move || -> T { ... }` capture by reference for local use or by move for cross-thread dispatch.
- **`spawn(...)` & `Task<T>`**: `spawn(move || -> T { ... })` or `spawn(worker_fn(arg))` returns `Task<T>` supporting `.await() -> T` (`.join()`), `.await_timeout_ms(ms: i64) -> Option<T>` (non-unit `Task<T>`), and `.is_done() -> bool`. Runtime helpers: `async::sleep_ms(ms)`, `async::yield_now()`, `async::num_cpus() -> i64`.
- **Shared State (`Shared<T>`, `Mutex<T>`, `RwLock<T>`)**:
  - `Shared::new(val)` — thread-safe reference-counted mutable cell with `.clone()`, `.get()`, `.set(v)`, `.with(|v: &mut T| -> R { ... })`, and `.strong_count() -> i64`.
  - `Mutex::new(val)` — mutual exclusion lock with `.clone()`, `.get()`, `.set(v)`, `.swap(v) -> T`, `.try_get() -> Option<T>`, `.with(|v: &mut T| -> R { ... })`, `.fetch_add(delta: i64) -> i64`, and `.is_poisoned() -> bool`.
  - `RwLock::new(val)` — reader/writer lock with `.clone()`, `.get()`, `.set(v)`, `.read(|v: &T| -> R { ... })`, `.write(|v: &mut T| -> R { ... })`, `.try_read() -> Option<T>`, and `.try_write(v) -> bool`.
- **Typed Channels (`Channel<T>`)**: `Channel::new()` (unbounded) and `Channel::bounded(cap: i64)` support `.send(v)`, `.try_send(v) -> bool`, `.recv() -> T`, `.try_recv() -> Option<T>`, `.recv_opt() -> Option<T>`, `.recv_timeout_ms(ms: i64) -> Option<T>`, `.close()`, `.is_closed() -> bool`, `.len() -> i64`, and `.is_empty() -> bool`.

```hl
struct Counter { hits: i64 }

fn main() -> i64 {
    let state = Shared::new(Counter { hits: 0 });
    let worker_state = state.clone();
    let task = spawn(move || -> i64 {
        worker_state.with(|c: &mut Counter| -> i64 {
            c.hits = c.hits + 1;
            c.hits
        })
    });
    match task.await_timeout_ms(1000) {
        Some(n) => n,
        None => 0,
    }
}
```
