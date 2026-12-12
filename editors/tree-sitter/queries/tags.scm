;; Tree-sitter symbol tags query for Helonium (.hl)

(struct_item
  name: (type_identifier) @name) @definition.class

(enum_item
  name: (type_identifier) @name) @definition.class

(port_item
  name: (type_identifier) @name) @definition.interface

(service_item
  name: (type_identifier) @name) @definition.class

(mock_item
  name: (type_identifier) @name) @definition.class

(function_item
  name: (identifier) @name) @definition.function

(function_signature_item
  name: (identifier) @name) @definition.method

(call_expression
  function: (identifier) @name) @reference.call

(call_expression
  function: (field_expression
    field: (field_identifier) @name)) @reference.call
