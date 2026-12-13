# Clean Architecture and Testing Pyramid

Helonium enforces Hexagonal Architecture (Ports and Adapters) directly at the AST and semantic levels. Architectural rules are not mere conventions—they are mechanically verified by the Helonium Oracle compiler pass (`helo oracle`).

## The Architectural Hierarchy

The Helonium project structure partitions code into four distinct tiers:

1. **Domain (`src/domain/`)**: Pure business logic with zero capabilities (`O402`).
2. **Ports (`src/ports/`)**: Pure interface traits defining operations and formal pre/post contracts (`O301`, `O306`).
3. **Adapters (`src/adapters/`)**: Concrete implementations interacting with external I/O, guarded by capability confinement (`O504`).
4. **Mocks (`mocks/`)**: Test doubles adhering strictly to port definitions without I/O (`O307`).

```
                +-------------------+
                |   src/domain/     | <--- Pure Business Logic (0 Caps)
                +---------+---------+
                          |
                          v
                +-------------------+
                |    src/ports/     | <--- Traits with requires/ensures
                +----+---------+----+
                     |         |
          +----------+         +----------+
          v                               v
+-------------------+           +-------------------+
|   src/adapters/   |           |      mocks/       |
| (Confined Caps)   |           |  (Pure Doubles)   |
+-------------------+           +-------------------+
```

## Step 1: Defining Ports with Contract Specifications

Ports declare abstract interfaces decorated with formal specification contracts (`requires` and `ensures`).

```hl
// src/ports/account_repo.hl
port AccountRepoPort {
    requires(id.len() > 0)
    ensures(result >= 0)
    fn get_balance(id: str) -> i64;

    requires(id.len() > 0 && amount > 0)
    ensures(result == true)
    fn credit(id: str, amount: i64) -> bool;
}
```

*Oracle Checks*:
- `O301`: Port declarations must remain pure and cannot declare system capabilities.
- `O306`: Contract specifications are statically validated against input types and return variables.

## Step 2: Domain Layer Implementation

The domain coordinates business operations through port references without binding to concrete I/O.

```hl
// src/domain/transfer_service.hl
struct TransferResult {
    success: bool,
    new_balance: i64,
}

fn transfer_funds<R: AccountRepoPort>(
    repo: &R,
    account_id: str,
    amount: i64
) -> Result<TransferResult, str> {
    if amount <= 0 {
        return Err("Transfer amount must be strictly positive");
    }

    let current: i64 = repo.get_balance(account_id);
    if current < amount {
        return Err("Insufficient funds for transfer");
    }

    let ok: bool = repo.credit(account_id, amount);
    if !ok {
        return Err("Failed to credit destination account");
    }

    let updated: i64 = repo.get_balance(account_id);
    Ok(TransferResult {
        success: true,
        new_balance: updated,
    })
}
```

*Oracle Rule*: `O402` blocks any adapter import or direct capability invocation within `src/domain/`.

## Step 3: Production Adapter Implementation

Adapters implement ports to communicate with external infrastructure like PostgreSQL.

```hl
// src/adapters/pg_account_repo.hl
struct PgAccountRepo {
    pg_handle: i64,
}

#[capabilities("db")]
impl AccountRepoPort for PgAccountRepo {
    fn get_balance(self, id: str) -> i64 {
        let mut p: Vec<str> = Vec::new();
        p.push(id);
        let res: Json = pg::query_json(self.pg_handle, "SELECT balance FROM accounts WHERE id = $1", &p);
        if res.len() > 0 {
            res.get_i64("balance")
        } else {
            0
        }
    }

    fn credit(self, id: str, amount: i64) -> bool {
        let mut p: Vec<str> = Vec::new();
        p.push(amount.to_str());
        p.push(id);
        let affected: i64 = pg::exec(self.pg_handle, "UPDATE accounts SET balance = balance + $1 WHERE id = $2", &p);
        affected > 0
    }
}
```

*Oracle Rule*: `O504` verifies that all capability declarations (`"db"`) are strictly confined to adapters.

## Step 4: The 3-Tier Testing Pyramid

Helonium enforces a strict testing hierarchy across three distinct tiers:

### 1. Unit Tests (`tests/unit/*.unit.hl`)

Unit tests evaluate domain services against mock ports in complete isolation:

```hl
// tests/unit/transfer.unit.hl
struct MockAccountRepo {
    balance: i64,
}

impl AccountRepoPort for MockAccountRepo {
    fn get_balance(self, id: str) -> i64 { self.balance }
    fn credit(self, id: str, amount: i64) -> bool { true }
}

fn test_valid_transfer() {
    let mock = MockAccountRepo { balance: 500 };
    let res = transfer_funds(&mock, "acc_100", 200);
    assert(res.is_ok());
}
```

*Oracle Rules*:
- `O308`: Unit tests cannot declare capabilities or invoke concrete adapters.
- `O307`: Mocks can only implement declared ports.

### 2. Integration Tests (`tests/integ/*.integ.hl`)

Integration tests verify adapter interactions against ephemeral database containers or local stubs. Capabilities (`"db"`, `"net"`) are granted explicitly.

### 3. E2E Tests (`tests/e2e/*.e2e.hl`)

End-to-end tests exercise the compiled binary against live system services, validating user journeys from HTTP entry point to database persistence.

## Running the Architecture Verification Suite

Execute the entire architecture verification and testing pyramid:

```bash
# 1. Verify architectural boundaries and invariants
helo oracle --verify

# 2. Run isolated unit tests
helo test --tier unit

# 3. Run integration and E2E test tiers
helo test --tier integ
helo test --tier e2e
```
