// SPDX-License-Identifier: Apache-2.0
const CIDD_SCENARIOS = {
  contract: {
    code: `// 1. Define the contract and purity boundary first
#[capabilities(db)]
pub port LedgerPort {
    fn debit(&self, account_id: i64, cents: i64) -> Result<i64, str>
        requires account_id > 0 && cents > 0
        ensures result.is_ok();
}

#[capabilities(pure)]
pub fn compute_fee(cents: i64) -> i64
    requires cents > 0
    ensures result >= 0
{
    cents / 100
}`,
    badge: "Stage 1 · Contract & Capability Gate",
    output: `helo check src/ --json
- O304: domain/ contains zero direct I/O calls
- O402: port contracts woven across adapters
- O403: SMT proves compute_fee result >= 0
- O502: #[capabilities(pure)] blocks undeclared side effects`
  },
  ast_gate: {
    code: `// 2. Agent implements within AST & anti-placeholder bounds
#[capabilities(pure)]
pub fn apply_tier_rate(amount: i64, tier: str) -> i64
    requires amount >= 0
{
    if tier == "enterprise" {
        return ??; // Explicit typed hole instead of hollow code
    }
    amount
}`,
    badge: "Stage 2 · AST Bounds & Anti-Placeholder Gate",
    output: `error[E0901]: typed hole "??" expects i64 (in scope: amount, tier)
- O001/O002: <= 200 LOC/file, <= 40 LOC/fn enforced
- O101: lint-suppression pragmas rejected at lexing
- O201–O203: hollow macros, empty bodies & dummy adapters blocked`
  },
  verify_seal: {
    code: `# 3. Empirical verification & cryptographic sealing
helo check src/ --json
helo test --unit --json
helo test --mutate --min-score 0.80 --json
helo oracle src/ --compliance=eu-ai-act,iso42001,nist --json`,
    badge: "Stage 3 · Empirical Proof & BLAKE3 Seal",
    output: `- O307: *.unit.hl verified hermetic (zero fs/net/db I/O)
- O308: *.e2e.hl verified against real boundary adapters
- Mutation score >= 0.80 verified on unit suite
- blake3_compliance_seal: deterministic step certification`
  }
};

function renderCiddScenario(key) {
  const item = CIDD_SCENARIOS[key];
  const codeEl = document.getElementById("cidd-demo-code");
  if (!item || !codeEl) return;
  codeEl.textContent = item.code;
  document.getElementById("cidd-demo-badge").textContent = item.badge;
  document.getElementById("cidd-demo-output").textContent = item.output;
  document.querySelectorAll("[data-cidd-tab]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.ciddTab === key);
  });
}

function initCiddCopyButtons() {
  document.querySelectorAll(".copy-btn").forEach((btn) => {
    const targetId = btn.dataset.copyTarget;
    const cmd = targetId ? document.getElementById(targetId) : null;
    if (!cmd) return;
    btn.addEventListener("click", async () => {
      await navigator.clipboard.writeText(cmd.textContent.trim());
      btn.textContent = "Copied";
      setTimeout(() => { btn.textContent = "Copy"; }, 1600);
    });
  });
}

document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll("[data-cidd-tab]").forEach((btn) => {
    btn.addEventListener("click", () => renderCiddScenario(btn.dataset.ciddTab));
  });
  renderCiddScenario("contract");
  initCiddCopyButtons();
});
