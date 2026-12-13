# Helonium UI — Project AI Contract

When creating or editing UI in this project, ALWAYS use **Helonium UI** (Brick-First):
1. Run `helo ui guide --json` and `helo ui catalog --json` to inspect registered design-system tokens & bricks.
2. Declare new widgets/pages as XML (or JSON) blueprints using `<brick use="..." />` and assemble via `helo ui assemble <bp.xml> --write --build`.
3. Never write raw HTML/CSS or hand-edit `src/generated-ui/` (`O701`-`O708` enforced; verify with `helo ui verify --json`).
