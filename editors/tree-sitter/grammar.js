/**
 * @file Tree-sitter grammar for Helonium v2.0 (.hl)
 * @author Helonium Contributors
 * @license Apache-2.0
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

const PREC = {
  ASSIGN: 1,
  OR: 2,
  AND: 3,
  EQ: 4,
  CMP: 5,
  RANGE: 6,
  ADD: 7,
  MUL: 8,
  CAST: 9,
  UNARY: 10,
  TRY: 11,
  CALL: 12,
  FIELD: 13,
  PRIMARY: 14,
};

const PRIMITIVE_TYPES = [
  'i8',
  'u8',
  'i16',
  'u16',
  'i32',
  'u32',
  'i64',
  'u64',
  'isize',
  'usize',
  'f32',
  'f64',
  'bool',
  'str',
];

function sepBy1(sep, rule) {
  return seq(rule, repeat(seq(sep, rule)));
}

function sepBy(sep, rule) {
  return optional(sepBy1(sep, rule));
}

function attachExprRules(rules, suffix, exprName) {
  const defRule = (ruleKey, nodeName, ruleFn) => {
    if (!suffix) {
      rules[ruleKey] = ruleFn;
    } else {
      const innerKey = `${ruleKey}_inner`;
      rules[innerKey] = ruleFn;
      rules[ruleKey] = $ => alias($[innerKey], $[nodeName]);
    }
  };
  defRule(`_unary${suffix}`, 'unary_expression', $ => prec(PREC.UNARY, seq(
    field('operator', choice('-', '!', '*')),
    field('operand', $[exprName]),
  )));
  defRule(`_borrow${suffix}`, 'borrow_expression', $ => prec(PREC.UNARY, seq(
    '&',
    optional('mut'),
    field('value', $[exprName]),
  )));
  defRule(`_try${suffix}`, 'try_expression', $ => prec.left(PREC.TRY, seq(
    field('expression', $[exprName]),
    '?',
  )));
  defRule(`_field${suffix}`, 'field_expression', $ => prec.left(PREC.FIELD, seq(
    field('value', $[exprName]),
    '.',
    field('field', $._field_name),
  )));
  defRule(`_index${suffix}`, 'index_expression', $ => prec.left(PREC.CALL, seq(
    field('value', $[exprName]),
    '[',
    field('index', $._expression),
    ']',
  )));
  defRule(`_call${suffix}`, 'call_expression', $ => prec.left(PREC.CALL, seq(
    field('function', choice(
      $._expr_name,
      $.scoped_identifier,
      $.turbofish_expression,
      suffix ? $[`_field${suffix}`] : $.field_expression,
      $.parenthesized_expression,
    )),
    field('arguments', $.arguments),
  )));
  defRule(`_cast${suffix}`, 'cast_expression', $ => prec.left(PREC.CAST, seq(
    field('value', $[exprName]),
    'as',
    field('type', $._type),
  )));
  defRule(`_range${suffix}`, 'range_expression', $ => prec.left(PREC.RANGE, seq(
    field('start', $[exprName]),
    choice('..', '..='),
    field('end', $[exprName]),
  )));
  defRule(`_binary${suffix}`, 'binary_expression', $ => choice(
    prec.left(PREC.OR, seq(field('left', $[exprName]), '||', field('right', $[exprName]))),
    prec.left(PREC.AND, seq(field('left', $[exprName]), '&&', field('right', $[exprName]))),
    prec.left(PREC.EQ, seq(field('left', $[exprName]), choice('==', '!='), field('right', $[exprName]))),
    prec.left(PREC.CMP, seq(field('left', $[exprName]), choice('<', '<=', '>', '>='), field('right', $[exprName]))),
    prec.left(PREC.ADD, seq(field('left', $[exprName]), choice('+', '-'), field('right', $[exprName]))),
    prec.left(PREC.MUL, seq(field('left', $[exprName]), choice('*', '/', '%'), field('right', $[exprName]))),
  ));
  defRule(`_assign${suffix}`, 'assignment_expression', $ => prec.right(PREC.ASSIGN, seq(
    field('left', $[exprName]),
    field('operator', choice('=', '+=', '-=', '*=', '/=')),
    field('right', $[exprName]),
  )));
}

module.exports = grammar({
  name: 'helonium',

  word: $ => $.identifier,

  extras: $ => [
    /\s/,
    $.doc_comment,
    $.line_comment,
    $.block_comment,
  ],

  conflicts: $ => [
    [$._expression, $.match_arm],
  ],

  rules: {
    source_file: $ => repeat($._item),

    // -----------------------------------------------------------------------
    // Comments
    // -----------------------------------------------------------------------
    doc_comment: _ => token(prec(2, seq('///', /[^\n]*/))),
    line_comment: _ => token(prec(1, seq('//', /[^\n]*/))),
    block_comment: _ => token(seq('/*', /[^*]*\*+([^/*][^*]*\*+)*/, '/')),

    // -----------------------------------------------------------------------
    // Contextual identifiers & keywords
    // -----------------------------------------------------------------------
    identifier: _ => /[a-zA-Z_][a-zA-Z0-9_]*/,

    // Keywords that parser treats contextually in declarations/clauses can
    // still appear as field/variable/parameter names (e.g. `port: str`, `service: str`).
    _contextual_keyword: _ => choice(
      'port',
      'service',
      'inject',
      'mock',
      'extern',
      'requires',
      'ensures',
    ),

    _ident: $ => choice(
      $.identifier,
      alias($._contextual_keyword, $.identifier),
    ),

    _expr_name: $ => choice(
      $.identifier,
      alias($._contextual_keyword, $.identifier),
      $.self,
    ),

    _field_name: $ => choice(
      alias($.identifier, $.field_identifier),
      alias($._contextual_keyword, $.field_identifier),
    ),
    _type_identifier: $ => choice(
      alias($.identifier, $.type_identifier),
      alias($._contextual_keyword, $.type_identifier),
    ),
    self: _ => 'self',
    super_self: _ => 'Self',
    visibility_modifier: _ => 'pub',

    // -----------------------------------------------------------------------
    // Attributes
    // -----------------------------------------------------------------------
    attribute_item: $ => seq(
      '#',
      optional('!'),
      '[',
      $.attribute,
      ']',
    ),

    attribute: $ => seq(
      field('name', $._ident),
      optional(field('arguments', $.attribute_arguments)),
    ),

    attribute_arguments: $ => seq(
      '(',
      sepBy(',', choice($._ident, $.string_literal, $.integer_literal)),
      optional(','),
      ')',
    ),

    // -----------------------------------------------------------------------
    // Top-level items
    // -----------------------------------------------------------------------
    _item: $ => choice(
      $.empty_statement,
      prec(-1, $.attribute_item),
      $.mod_declaration,
      $.use_declaration,
      $.extern_declaration,
      $.function_item,
      $.struct_item,
      $.enum_item,
      $.impl_item,
      $.port_item,
      $.service_item,
      $.mock_item,
    ),

    mod_declaration: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'mod',
      field('name', $._ident),
      choice(';', $.declaration_list),
    ),

    declaration_list: $ => seq('{', repeat($._item), '}'),

    use_declaration: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'use',
      field('argument', $._use_tree),
      ';',
    ),

    _use_tree: $ => choice(
      $.use_wildcard,
      $.use_list,
      $.use_path,
      $._ident,
    ),

    use_path: $ => prec.left(seq(
      field('path', $._ident),
      '::',
      field('name', $._use_tree),
    )),

    use_wildcard: _ => '*',

    use_list: $ => seq(
      '{',
      sepBy(',', $._use_tree),
      optional(','),
      '}',
    ),

    extern_declaration: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'extern',
      optional(field('abi', $.string_literal)),
      choice(
        $.extern_block,
        $.function_signature_item,
      ),
    ),

    extern_block: $ => seq(
      '{',
      repeat($.function_signature_item),
      '}',
    ),

    function_signature_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'fn',
      field('name', $._ident),
      optional(field('type_parameters', $.type_parameters)),
      field('parameters', $.parameters),
      optional(seq('->', field('return_type', $._type))),
      repeat($.contract_clause),
      ';',
    ),

    function_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'fn',
      field('name', $._ident),
      optional(field('type_parameters', $.type_parameters)),
      field('parameters', $.parameters),
      optional(seq('->', field('return_type', $._type))),
      repeat($.contract_clause),
      field('body', $.block),
    ),

    contract_clause: $ => choice(
      seq('requires', field('condition', $._expression_no_struct)),
      seq('ensures', field('condition', $._expression_no_struct)),
    ),

    type_parameters: $ => seq(
      '<',
      sepBy1(',', $._type_identifier),
      optional(','),
      '>',
    ),

    type_arguments: $ => seq(
      '<',
      sepBy1(',', $._type),
      optional(','),
      '>',
    ),

    parameters: $ => seq(
      '(',
      sepBy(',', choice($.self_parameter, $.parameter)),
      optional(','),
      ')',
    ),

    self_parameter: $ => seq(
      optional('&'),
      optional('mut'),
      $.self,
    ),

    parameter: $ => seq(
      optional('mut'),
      field('name', $._ident),
      ':',
      field('type', $._type),
    ),

    struct_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'struct',
      field('name', $._type_identifier),
      optional(field('type_parameters', $.type_parameters)),
      choice(
        $.field_declaration_list,
        ';',
      ),
    ),

    field_declaration_list: $ => seq(
      '{',
      sepBy(choice(',', ';'), $.field_declaration),
      optional(choice(',', ';')),
      '}',
    ),

    field_declaration: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      field('name', $._field_name),
      ':',
      field('type', $._type),
    ),

    enum_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'enum',
      field('name', $._type_identifier),
      optional(field('type_parameters', $.type_parameters)),
      field('body', $.enum_variant_list),
    ),

    enum_variant_list: $ => seq(
      '{',
      sepBy(',', $.enum_variant),
      optional(','),
      '}',
    ),

    enum_variant: $ => seq(
      repeat($.attribute_item),
      field('name', $._ident),
      optional(choice(
        seq('(', sepBy1(',', $._type), optional(','), ')'),
        $.field_declaration_list,
      )),
    ),

    impl_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'impl',
      optional(field('type_parameters', $.type_parameters)),
      field('type', $._impl_target),
      optional(seq(
        'for',
        field('for_type', $._impl_target),
      )),
      field('body', $.impl_body),
    ),

    _impl_target: $ => seq(
      $._type_identifier,
      optional(field('type_arguments', $.type_arguments)),
    ),

    impl_body: $ => seq(
      '{',
      repeat($.function_item),
      '}',
    ),

    port_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'port',
      field('name', $._type_identifier),
      optional(field('type_parameters', $.type_parameters)),
      field('body', $.port_body),
    ),

    port_body: $ => seq(
      '{',
      repeat($.function_signature_item),
      '}',
    ),

    service_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'service',
      field('name', $._type_identifier),
      optional(field('type_parameters', $.type_parameters)),
      field('body', $.service_body),
    ),

    service_body: $ => seq(
      '{',
      sepBy(choice(',', ';'), $.service_field),
      optional(choice(',', ';')),
      '}',
    ),

    service_field: $ => seq(
      optional($.visibility_modifier),
      optional('inject'),
      field('name', $._field_name),
      ':',
      field('type', $._type),
    ),

    mock_item: $ => seq(
      repeat($.attribute_item),
      optional($.visibility_modifier),
      'mock',
      field('name', $._type_identifier),
      'for',
      field('port', $._type_identifier),
      field('body', $.mock_body),
    ),

    mock_body: $ => seq(
      '{',
      repeat(choice(
        $.function_item,
        seq($.field_declaration, optional(choice(',', ';'))),
      )),
      '}',
    ),

    // -----------------------------------------------------------------------
    // Types
    // -----------------------------------------------------------------------
    _type: $ => choice(
      $.primitive_type,
      $.unit_type,
      $.tuple_type,
      $.slice_type,
      $.reference_type,
      $.generic_type,
      $.scoped_type_identifier,
      $.super_self,
      $._type_identifier,
    ),

    primitive_type: _ => choice(...PRIMITIVE_TYPES),

    unit_type: _ => seq('(', ')'),

    tuple_type: $ => seq(
      '(',
      $._type,
      ',',
      sepBy(',', $._type),
      optional(','),
      ')',
    ),

    slice_type: $ => seq(
      '[',
      field('element', $._type),
      optional(seq(';', field('length', $._expression))),
      ']',
    ),

    reference_type: $ => prec.right(seq(
      '&',
      optional('mut'),
      field('type', $._type),
    )),

    generic_type: $ => prec(2, seq(
      field('type', choice($._type_identifier, $.scoped_type_identifier)),
      field('type_arguments', $.type_arguments),
    )),

    scoped_type_identifier: $ => prec.left(1, seq(
      field('path', $._ident),
      repeat1(seq('::', field('name', $._type_identifier))),
    )),

    // -----------------------------------------------------------------------
    // Blocks & Statements
    // -----------------------------------------------------------------------
    block: $ => seq(
      '{',
      repeat($._statement),
      optional(field('tail', $._expression)),
      '}',
    ),

    _statement: $ => choice(
      $.empty_statement,
      $.let_statement,
      $.while_statement,
      $.loop_statement,
      $.for_statement,
      $.break_statement,
      $.continue_statement,
      $.return_statement,
      $.expression_statement,
    ),

    empty_statement: _ => ';',

    let_statement: $ => seq(
      'let',
      optional('mut'),
      field('name', $._ident),
      optional(seq(':', field('type', $._type))),
      '=',
      field('value', $._expression),
      ';',
    ),

    while_statement: $ => seq(
      'while',
      field('condition', $._expression_no_struct),
      field('body', $.block),
    ),

    loop_statement: $ => seq(
      'loop',
      field('body', $.block),
    ),

    for_statement: $ => seq(
      'for',
      field('pattern', $._ident),
      'in',
      field('iterable', $._expression_no_struct),
      field('body', $.block),
    ),

    break_statement: _ => seq('break', ';'),

    continue_statement: _ => seq('continue', ';'),

    return_statement: $ => prec.right(choice(
      seq('return', ';'),
      seq('return', field('value', $._expression), optional(';')),
    )),

    expression_statement: $ => choice(
      seq($._expression, ';'),
      prec(-1, $.if_expression),
      prec(-1, $.match_expression),
      prec(-1, $.block_expression),
    ),

    // -----------------------------------------------------------------------
    // Expressions
    // -----------------------------------------------------------------------
    _expression: $ => choice(
      $.assignment_expression,
      $.binary_expression,
      $.range_expression,
      $.cast_expression,
      $.unary_expression,
      $.borrow_expression,
      $.try_expression,
      $.call_expression,
      $.field_expression,
      $.index_expression,
      $.struct_expression,
      $.if_expression,
      $.match_expression,
      $.block_expression,
      $._primary_literal_or_ident,
    ),

    _expression_no_struct: $ => choice(
      $._assign_no_struct,
      $._binary_no_struct,
      $._range_no_struct,
      $._cast_no_struct,
      $._unary_no_struct,
      $._borrow_no_struct,
      $._try_no_struct,
      $._call_no_struct,
      $._field_no_struct,
      $._index_no_struct,
      $._primary_literal_or_ident,
    ),

    assignment_expression: $ => $._assign,
    binary_expression: $ => $._binary,
    range_expression: $ => $._range,
    cast_expression: $ => $._cast,
    unary_expression: $ => $._unary,
    borrow_expression: $ => $._borrow,
    try_expression: $ => $._try,
    call_expression: $ => $._call,
    field_expression: $ => $._field,
    index_expression: $ => $._index,

    // Generated pairs so _expression_no_struct emits standard node names
    // without allowing unparenthesized StructLit before `{`.
    ...(() => {
      const r = {};
      attachExprRules(r, '', '_expression');
      attachExprRules(r, '_no_struct', '_expression_no_struct');
      return r;
    })(),

    _primary_literal_or_ident: $ => choice(
      $.unit_expression,
      $.parenthesized_expression,
      $.tuple_expression,
      $.array_expression,
      $.typed_hole,
      $.boolean_literal,
      $.integer_literal,
      $.float_literal,
      $.string_literal,
      $.scoped_identifier,
      $.turbofish_expression,
      $._expr_name,
    ),

    block_expression: $ => prec(-1, $.block),

    unit_expression: _ => seq('(', ')'),

    parenthesized_expression: $ => seq('(', $._expression, ')'),

    tuple_expression: $ => seq(
      '(',
      $._expression,
      ',',
      sepBy(',', $._expression),
      optional(','),
      ')',
    ),

    array_expression: $ => seq(
      '[',
      choice(
        sepBy(',', $._expression),
        seq($._expression, ';', $._expression),
      ),
      optional(','),
      ']',
    ),

    typed_hole: _ => '??',

    boolean_literal: _ => choice('true', 'false'),

    integer_literal: _ => token(choice(
      /0[xX][0-9a-fA-F][0-9a-fA-F_]*/,
      /0[bB][01][01_]*/,
      /[0-9][0-9_]*/,
    )),

    float_literal: _ => token(choice(
      /[0-9][0-9_]*\.[0-9][0-9_]*([eE][+-]?[0-9_]+)?/,
      /[0-9][0-9_]*[eE][+-]?[0-9_]+/,
    )),

    string_literal: $ => seq(
      '"',
      repeat(choice(
        $.string_content,
        $.escape_sequence,
      )),
      '"',
    ),

    string_content: _ => token.immediate(prec(1, /[^"\\]+/)),

    escape_sequence: _ => token.immediate(seq('\\', /./)),

    scoped_identifier: $ => prec.left(PREC.PRIMARY, seq(
      field('path', choice($._expr_name, $.super_self)),
      '::',
      field('name', $._ident),
    )),

    turbofish_expression: $ => prec.left(PREC.PRIMARY, seq(
      field('path', choice($._expr_name, $.scoped_identifier)),
      '::',
      field('type_arguments', $.type_arguments),
      optional(seq('::', field('member', $._ident))),
    )),

    struct_expression: $ => prec(PREC.PRIMARY - 1, seq(
      field('name', choice($._expr_name, $.scoped_identifier, $.turbofish_expression)),
      field('body', $.field_initializer_list),
    )),

    field_initializer_list: $ => seq(
      '{',
      sepBy(',', $.field_initializer),
      optional(','),
      '}',
    ),

    field_initializer: $ => seq(
      field('field', $._field_name),
      optional(seq(':', field('value', $._expression))),
    ),

    arguments: $ => seq(
      '(',
      sepBy(',', $._expression),
      optional(','),
      ')',
    ),

    if_expression: $ => prec.right(seq(
      'if',
      field('condition', $._expression_no_struct),
      field('consequence', $.block),
      optional($.else_clause),
    )),

    else_clause: $ => seq(
      'else',
      choice(
        $.block,
        $.if_expression,
      ),
    ),

    match_expression: $ => seq(
      'match',
      field('value', $._expression_no_struct),
      field('body', $.match_block),
    ),

    match_block: $ => seq(
      '{',
      repeat($.match_arm),
      optional($.last_match_arm),
      '}',
    ),

    match_arm: $ => choice(
      seq(
        field('pattern', $.match_pattern),
        '=>',
        field('value', choice($.block_expression, $.if_expression, $.match_expression)),
      ),
      seq(
        field('pattern', $.match_pattern),
        '=>',
        field('value', $._expression),
        ',',
      ),
    ),

    last_match_arm: $ => seq(
      field('pattern', $.match_pattern),
      '=>',
      field('value', $._expression),
    ),

    match_pattern: $ => choice(
      $.wildcard_pattern,
      $.boolean_literal,
      $.integer_literal,
      $.negative_literal,
      $.enum_variant_pattern,
    ),

    wildcard_pattern: _ => '_',

    negative_literal: $ => seq('-', $.integer_literal),

    enum_variant_pattern: $ => seq(
      field('enum', $._type_identifier),
      '::',
      field('variant', $._ident),
      optional(seq(
        '(',
        sepBy(',', choice($.wildcard_pattern, $._ident)),
        optional(','),
        ')',
      )),
    ),
  },
});
