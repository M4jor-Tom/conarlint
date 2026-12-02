// Use Oxlint's parsed function boundaries, not S138 (nonblank lines of code).
module.exports = {
  meta: {name: 'conarlint'},
  rules: {'function-lines': {
    meta: {schema: [{type: 'integer', minimum: 1}]},
    create(context) {
      const source = context.sourceCode;
      const [limit] = context.options;
      function check(fn) {
        if (!fn.body) { return; } // Type-only signatures have no body.
        const parent = fn.parent;
        const method = parent.value === fn && (parent.type === 'MethodDefinition' ||
          (parent.type === 'Property' && (parent.method || parent.kind !== 'init')));
        const decl = method ? parent : fn;
        const lastDecorator = decl.decorators?.at(-1);
        const first = lastDecorator ? source.getTokenAfter(lastDecorator) : source.getFirstToken(decl);
        // ponytail: nested spans reread shared text; index physical breaks if this becomes hot.
        const span = source.text.slice(first.range[0], fn.range[1]);
        const count = 1 + (span.match(/\r\n|[\r\n]/g)?.length ?? 0);
        if (count > limit) {
          context.report({node: first, message: `Function spans ${count} physical lines (maximum ${limit}).`});
        }
      }
      return {FunctionDeclaration: check, FunctionExpression: check, ArrowFunctionExpression: check};
    },
  }},
};
