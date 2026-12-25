const single = '// @aristo intent("single")';
const double = "// @aristo intent(\"double\")";
const template = `
// @aristo intent("template")
${`nested ${"// @aristo intent('string in substitution')"}
// @aristo intent("nested")
`}
`;
const pattern = /[// @aristo intent("regex")]/;
const view = <pre>
  // @aristo intent("JSX text")
  <b>not code</b>
</pre>;
/*
// @aristo intent("block comment")
*/
function block() {}
/**
// @aristo intent("JSDoc")
 */
function docs() {}
