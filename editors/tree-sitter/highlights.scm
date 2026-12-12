;; Tree-sitter syntax highlights for Helonium v2.0 (.hl)

; Comments
(doc_comment) @comment.documentation
(line_comment) @comment
(block_comment) @comment

; Attributes
(attribute_item) @attribute
(attribute
  name: (identifier) @attribute)

; Keywords & Controls
[
  "if"
  "else"
  "match"
  "for"
  "in"
  "while"
  "loop"
  "break"
  "continue"
  "return"
] @keyword.control

[
  "fn"
  "struct"
  "enum"
  "impl"
  "let"
  "mut"
  "mod"
  "use"
  "port"
  "service"
  "inject"
  "mock"
  "extern"
  "as"
] @keyword

(visibility_modifier) @keyword.modifier
[
  "requires"
  "ensures"
] @keyword.contract

; Special Builtins & Literals
(boolean_literal) @constant.builtin
(typed_hole) @constant.builtin
[(self) (super_self)] @variable.builtin
(wildcard_pattern) @variable.builtin

((identifier) @constant.builtin
  (#any-of? @constant.builtin "Some" "None" "Ok" "Err" "result"))

((identifier) @keyword
  (#eq? @keyword "spawn"))

; Types
(primitive_type) @type.builtin
(type_identifier) @type

((type_identifier) @type.builtin
  (#any-of? @type.builtin
    "Bytes" "Json" "Db" "QueryRows" "Vec" "Map" "Set" "Option" "Result"
    "Secret" "AiModel" "Server" "Request" "HttpResponse" "SseSink" "Channel" "Task"
    "Shared" "Mutex" "RwLock" "Fn" "Tensor" "Tape" "PdcaTrainer" "MmapRegion"
    "ShmRegion" "Plugin" "VNode" "StyleSpec" "A11yProps" "ColorToken"
    "SpaceToken" "RadiusToken" "FontSizeToken" "FontWeightToken" "ShadowToken"
    "TransitionToken" "AsyncState" "CircuitBreakerSpec"))

; Modules & Scoped Paths
(scoped_identifier
  path: (identifier) @module)

(use_path
  path: (identifier) @module)

((scoped_identifier
  path: (identifier) @module.builtin)
  (#any-of? @module.builtin
    "fs" "db" "http" "ws" "pg" "redis" "crypto" "auth" "json" "toml" "csv"
    "regex" "encoding" "zip" "doc" "time" "uuid" "log" "sys" "deming" "io"
    "argon" "ai" "ui" "simd" "gpu" "cli" "async" "plugin" "ockham"))

; Functions, Methods, Fields & Parameters
(function_item
  name: (identifier) @function)

(function_signature_item
  name: (identifier) @function.method)

(call_expression
  function: (identifier) @function.call)

(call_expression
  function: (scoped_identifier
    name: (identifier) @function.call))

(call_expression
  function: (field_expression
    field: (field_identifier) @function.method))

(enum_variant
  name: (identifier) @constructor)

(enum_variant_pattern
  enum: (type_identifier)? @type
  variant: (identifier) @constructor)

(parameter
  name: (identifier) @variable.parameter)

(field_identifier) @property

; Literals
(string_literal) @string
(escape_sequence) @string.escape
(integer_literal) @number
(float_literal) @number.float

; Operators & Punctuation
[
  "->"
  "=>"
  "::"
  "?"
  ".."
  "..="
  "+"
  "-"
  "*"
  "/"
  "%"
  "="
  "+="
  "-="
  "*="
  "/="
  "=="
  "!="
  "<"
  "<="
  ">"
  ">="
  "&&"
  "||"
  "!"
  "&"
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  ","
  ";"
  ":"
  "."
] @punctuation.delimiter
