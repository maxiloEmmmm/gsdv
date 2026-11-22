// 解析回调源码（acorn），找出自由变量（闭包里引用的外部名字）。mocks/g2.js 捕获时按这些名字
// 取模块作用域里的值，convert.mjs 转换时用同一套解析。
import * as acorn from 'acorn';

const OPTS = { ecmaVersion: 'latest', sourceType: 'module' };

// 函数源码 → 函数节点；方法简写 `f(x) {…}` 也能解析。失败返回 null。
export function parseFn(src) {
  try {
    const node = acorn.parseExpressionAt(`(${src})`, 0, OPTS);
    if (/Function/.test(node.type)) return node;
  } catch {}
  try {
    const node = acorn.parseExpressionAt(`({${src}})`, 0, OPTS);
    const p = node.properties && node.properties[0];
    if (p && p.value && /Function/.test(p.value.type)) return p.value;
  } catch {}
  return null;
}

const SKIP = new Set(['type', 'start', 'end', 'loc', 'range', 'raw']);

// 模式里声明的名字。
export function patternNames(p, out = []) {
  if (!p) return out;
  switch (p.type) {
    case 'Identifier': out.push(p.name); break;
    case 'ObjectPattern': for (const q of p.properties) patternNames(q.type === 'RestElement' ? q.argument : q.value, out); break;
    case 'ArrayPattern': for (const q of p.elements) patternNames(q, out); break;
    case 'AssignmentPattern': patternNames(p.left, out); break;
    case 'RestElement': patternNames(p.argument, out); break;
  }
  return out;
}

// 函数体里（不进入嵌套函数）声明的名字：var / let / const / function / class / catch 参数。
function hoisted(body, out) {
  const visit = (n) => {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach(visit);
    if (!n.type) return;
    if (n.type === 'VariableDeclaration') for (const d of n.declarations) { patternNames(d.id, out); visit(d.init); }
    else if (n.type === 'FunctionDeclaration') { if (n.id) out.push(n.id.name); }
    else if (n.type === 'ClassDeclaration') { if (n.id) out.push(n.id.name); }
    else if (/Function/.test(n.type)) return;
    else if (n.type === 'CatchClause') { patternNames(n.param, out); visit(n.body); }
    else for (const k of Object.keys(n)) if (!SKIP.has(k)) visit(n[k]);
  };
  visit(body);
  return out;
}

// 自由变量（按出现顺序去重）。
export function freeVars(fn) {
  const out = [];
  const seen = new Set();
  const ref = (name, scopes) => {
    if (scopes.some((s) => s.has(name)) || seen.has(name)) return;
    seen.add(name);
    out.push(name);
  };
  const fnScope = (f, scopes) => {
    const s = new Set();
    if (f.id && f.type === 'FunctionExpression') s.add(f.id.name);
    for (const p of f.params) patternNames(p, []).forEach((n) => s.add(n));
    hoisted(f.body, []).forEach((n) => s.add(n));
    if (f.type !== 'ArrowFunctionExpression') s.add('arguments');
    const inner = [...scopes, s];
    for (const p of f.params) pattern(p, inner);
    visit(f.body, inner);
  };
  // 模式：只访问默认值和计算属性键。
  const pattern = (p, scopes) => {
    if (!p) return;
    switch (p.type) {
      case 'ObjectPattern':
        for (const q of p.properties) {
          if (q.type === 'RestElement') pattern(q.argument, scopes);
          else { if (q.computed) visit(q.key, scopes); pattern(q.value, scopes); }
        }
        break;
      case 'ArrayPattern': p.elements.forEach((q) => pattern(q, scopes)); break;
      case 'AssignmentPattern': pattern(p.left, scopes); visit(p.right, scopes); break;
      case 'RestElement': pattern(p.argument, scopes); break;
      case 'MemberExpression': visit(p, scopes); break;
    }
  };
  const visit = (n, scopes) => {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach((x) => visit(x, scopes));
    switch (n.type) {
      case undefined: return;
      case 'Identifier': return ref(n.name, scopes);
      case 'FunctionExpression': case 'ArrowFunctionExpression': case 'FunctionDeclaration': return fnScope(n, scopes);
      case 'MemberExpression': visit(n.object, scopes); if (n.computed) visit(n.property, scopes); return;
      case 'Property': case 'PropertyDefinition': case 'MethodDefinition':
        if (n.computed) visit(n.key, scopes);
        if (n.value) visit(n.value, scopes);
        return;
      case 'VariableDeclarator': pattern(n.id, scopes); visit(n.init, scopes); return;
      case 'CatchClause': pattern(n.param, scopes); visit(n.body, scopes); return;
      case 'LabeledStatement': visit(n.body, scopes); return;
      case 'BreakStatement': case 'ContinueStatement': return;
      case 'AssignmentExpression': if (n.left.type === 'Identifier') ref(n.left.name, scopes); else pattern(n.left, scopes); visit(n.right, scopes); return;
      case 'ClassDeclaration': case 'ClassExpression': visit(n.superClass, scopes); visit(n.body, scopes); return;
      case 'MetaProperty': return;
    }
    for (const k of Object.keys(n)) if (!SKIP.has(k)) visit(n[k], scopes);
  };
  fnScope(fn, []);
  return out;
}
