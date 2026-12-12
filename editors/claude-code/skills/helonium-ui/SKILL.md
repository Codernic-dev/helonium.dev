---
name: helonium-ui
description: Mandatory Brick-First UI workflow for Helonium UI (helo ui). Use whenever authoring, assembling, or auditing frontend components or pages.
---
<?xml version="1.0" encoding="UTF-8"?>
<codernic_skill name="helonium-ui">
  <mandate>Never write raw HTML, raw CSS, or hand-edited src/generated-ui/ files in a Helonium project. Always author through Helonium UI (ui/).</mandate>
  <workflow>
    <step n="1">Run `helo ui guide --json` and `helo ui catalog --json`.</step>
    <step n="2">Author XML/JSON blueprint with `&lt;brick use="..." a11y="..." /&gt;`.</step>
    <step n="3">Run `helo ui assemble &lt;bp.xml&gt; --write --build --json`.</step>
    <step n="4">Verify with `helo ui verify --json` (O701-O708).</step>
  </workflow>
</codernic_skill>
