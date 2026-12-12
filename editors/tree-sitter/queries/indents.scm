;; Tree-sitter indentation queries for Helonium (.hl)

[
  (block)
  (field_declaration_list)
  (enum_variant_list)
  (impl_body)
  (port_body)
  (service_body)
  (mock_body)
  (match_block)
  (extern_block)
  (declaration_list)
  (field_initializer_list)
  (arguments)
  (parameters)
  (array_expression)
] @indent.begin

[
  "}"
  "]"
  ")"
] @indent.end

[
  "}"
  "]"
  ")"
] @indent.branch
