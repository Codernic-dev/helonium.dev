---
name: helonium-ui
description: Mandatory Brick-First UI workflow for Helonium UI (helo ui). Use whenever authoring, assembling, or auditing frontend components or pages.
---
<?xml version="1.0" encoding="UTF-8"?>
<codernic_skill name="helonium-ui">
  <mandate>Never write raw HTML, raw CSS, or hand-edited src/generated-ui/ files in a Helonium project. Always author through Helonium UI (ui/).</mandate>
  <workflow>
    <step n="1">Discover bricks and tokens: run `helo ui guide --json` and `helo ui catalog --json`.</step>
    <step n="2">Author an XML or JSON component blueprint composing registered bricks with `&lt;brick use="..." a11y="..." /&gt;`.</step>
    <step n="3">Assemble and build: run `helo ui assemble &lt;bp.xml&gt; --write --build --json`.</step>
    <step n="4">Verify O701-O708 and anti-drift: run `helo ui verify --json`.</step>
  </workflow>
  <oracles>O701 FSD layers, O702 no raw DOM or brick reinvention, O703 tokens only, O704 pure views, O705 exhaustive match, O706 A11yProps required, O707 single export, O708 BLAKE3 anti-drift.</oracles>
</codernic_skill>
