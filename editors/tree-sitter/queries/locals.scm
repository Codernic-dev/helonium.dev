;; Tree-sitter local variable scopes for Helonium (.hl)

(function_item) @local.scope
(block) @local.scope
(if_expression) @local.scope
(while_statement) @local.scope
(loop_statement) @local.scope
(for_statement) @local.scope
(match_arm) @local.scope

(parameter
  name: (identifier) @local.definition)

(let_statement
  name: (identifier) @local.definition)

(for_statement
  pattern: (identifier) @local.definition)

(identifier) @local.reference
