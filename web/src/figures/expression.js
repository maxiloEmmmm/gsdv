/**
 * The expression language of gsdv's figures: `{"expr": "d.done / d.total"}` where G2 and G6 take a
 * callback (docs/chart-authoring.md, "Expressions"). The text comes from a panel, so it is parsed
 * and walked here and never run as JavaScript: only the names, operators and methods below exist,
 * anything else is null.
 */
import jsep from "jsep";
import jsepObject from "@jsep-plugin/object";
import { format as numberFormat } from "d3-format";
import { utcFormat } from "d3-time-format";

jsep.plugins.register(jsepObject);
jsep.addBinaryOp("**", 11, true);

/** Compiled expressions by their text, so a row does not parse again. */
const compiled = new Map();

/** `value` as a Date, or null. Example: "2026-11-03" -> 3 Nov 2026 UTC; "x" -> null. */
export function toDate(value) {
  if (value instanceof Date) {
    return value;
  }
  const local = typeof value === "string" && /\d\d:\d\d(:\d\d(\.\d+)?)?$/.test(value) && /^\d{4}-/.test(value);
  const date = new Date(local && !/[+-]\d\d:?\d\d$/.test(value.slice(16)) ? `${value.replace(" ", "T")}Z` : value);
  return Number.isNaN(date.getTime()) ? null : date;
}

/**
 * A value in a d3 number format, a strftime pattern, or dayjs tokens for a date.
 *
 * Example: (0.256, ".1%") -> "25.6%"; ("2026-11-03", "%m/%d") -> "11/03"; (date, "YYYY/MM") -> "2026/11".
 */
export function formatValue(value, pattern) {
  if (isTimePattern(pattern)) {
    const date = toDate(value);
    return date ? utcFormat(pattern)(date) : String(value ?? "");
  }
  if (value instanceof Date) {
    const tokens = { YYYY: "%Y", YY: "%y", MMM: "%b", MM: "%m", M: "%-m", DD: "%d", D: "%-d", HH: "%H", H: "%-H", mm: "%M", ss: "%S" };
    return utcFormat(pattern.replace(/YYYY|YY|MMM|MM|M|DD|D|HH|H|mm|ss/g, (token) => tokens[token]))(value);
  }
  return numberFormat(pattern)(value);
}

/** Whether a format is strftime. Example: "%Y-%m" -> true; ".1%" -> false. */
export function isTimePattern(pattern) {
  return /%-?[a-zA-Z]/.test(pattern);
}

/** `Math.x` that expressions may call; random is fixed so a figure draws the same again. */
const MATH = Object.fromEntries(
  ["abs", "sign", "floor", "ceil", "round", "trunc", "sqrt", "cbrt", "pow", "exp", "log", "log2", "log10",
    "sin", "cos", "tan", "atan", "atan2", "hypot", "min", "max"].map((name) => [name, Math[name]]),
);
MATH.random = () => 0.5;

/** Functions called by name. */
const FUNCTIONS = {
  ...MATH,
  Number,
  String,
  number: Number,
  string: String,
  parseFloat,
  parseInt,
  isNaN: Number.isNaN,
  isFinite: Number.isFinite,
  format: formatValue,
  time: (value, pattern) => formatValue(toDate(value) ?? "", pattern),
  len: (text) => [...String(text)].length,
  upper: (text) => String(text).toUpperCase(),
  lower: (text) => String(text).toLowerCase(),
  trim: (text) => String(text).trim(),
  contains: (text, part) => String(text).includes(part),
  startsWith: (text, part) => String(text).startsWith(part),
  endsWith: (text, part) => String(text).endsWith(part),
  Date: (...parts) => (parts.length > 1 ? new Date(Date.UTC(...parts)) : toDate(parts[0])),
};

/** Functions of the named objects, e.g. `Date.UTC(2026, 0, 1)`. */
const STATICS = {
  Math: MATH,
  Number: { isNaN: Number.isNaN, isFinite: Number.isFinite, parseFloat, parseInt },
  Date: { UTC: Date.UTC, parse: (text) => toDate(text)?.getTime() ?? null },
};

/** Methods by the type of what they are called on. */
const METHODS = {
  string: new Set(["toUpperCase", "toLowerCase", "trim", "trimStart", "trimEnd", "slice", "substring", "substr",
    "includes", "startsWith", "endsWith", "indexOf", "lastIndexOf", "charAt", "charCodeAt", "at", "concat",
    "localeCompare", "split", "toString"]),
  number: new Set(["toFixed", "toPrecision", "toLocaleString", "toString"]),
  array: new Set(["includes", "indexOf", "join", "slice", "at", "concat"]),
};

/** Methods written otherwise than the browser's. */
const TEXT_METHODS = {
  replace: (text, from, to) => text.split(String(from)).join(String(to)),
  replaceAll: (text, from, to) => text.split(String(from)).join(String(to)),
  replaceRegex: (text, pattern, flags, to) => text.replace(new RegExp(pattern, flags), to),
  splitRegex: (text, pattern) => text.split(new RegExp(pattern)),
  testRegex: (text, pattern, flags) => new RegExp(pattern, flags).test(text),
  repeat: (text, times) => text.repeat(Math.min(Math.max(times, 0), 1e4)),
  padStart: (text, length, fill) => text.padStart(Math.min(length, 1e4), fill),
  padEnd: (text, length, fill) => text.padEnd(Math.min(length, 1e4), fill),
};

/** Calls method `name` of `target`. Example: (3.14159, "toFixed", [2]) -> "3.14"; unknown -> null. */
function callMethod(target, name, args) {
  if (target instanceof Date) {
    const read = /^get(UTC)?(FullYear|Month|Date|Day|Hours|Minutes|Seconds|Milliseconds)$/.exec(name);
    if (read) {
      return target[`getUTC${read[2]}`]();
    }
    return ["getTime", "valueOf", "toISOString"].includes(name) ? target[name]() : null;
  }
  const type = Array.isArray(target) ? "array" : typeof target;
  if (type === "string" && Object.hasOwn(TEXT_METHODS, name)) {
    return TEXT_METHODS[name](target, ...args);
  }
  return METHODS[type]?.has(name) ? target[name](...args) : null;
}

/** Own field `name` of `target`. Example: ({a: 1}, "a") -> 1; ("abc", "length") -> 3; else null. */
function field(target, name) {
  if (target === null || target === undefined) {
    return null;
  }
  if (name === "length" && (typeof target === "string" || Array.isArray(target))) {
    return target.length;
  }
  return Object.hasOwn(Object(target), name) ? target[name] : null;
}

const BINARY = {
  "+": (a, b) => a + b, "-": (a, b) => a - b, "*": (a, b) => a * b, "/": (a, b) => a / b, "%": (a, b) => a % b,
  "**": (a, b) => a ** b, "|": (a, b) => a | b,
  "==": (a, b) => a == b, "!=": (a, b) => a != b, "===": (a, b) => a === b, "!==": (a, b) => a !== b, // eslint-disable-line eqeqeq
  "<": (a, b) => a < b, "<=": (a, b) => a <= b, ">": (a, b) => a > b, ">=": (a, b) => a >= b,
};

/** The value of a syntax node with the names of `scope`. */
function evaluate(node, scope) {
  switch (node.type) {
    case "Literal":
      return node.value;
    case "Identifier":
      if (Object.hasOwn(scope, node.name)) {
        return scope[node.name];
      }
      return { NaN, Infinity }[node.name] ?? null;
    case "MemberExpression": {
      const name = node.computed ? evaluate(node.property, scope) : node.property.name;
      if (node.object.type === "Identifier" && node.object.name === "Math") {
        return { PI: Math.PI, E: Math.E }[name] ?? null;
      }
      return field(evaluate(node.object, scope), name);
    }
    case "CallExpression": {
      const args = () => node.arguments.map((argument) => evaluate(argument, scope));
      const { callee } = node;
      if (callee.type === "Identifier") {
        return Object.hasOwn(FUNCTIONS, callee.name) ? FUNCTIONS[callee.name](...args()) : null;
      }
      if (callee.type !== "MemberExpression" || callee.computed) {
        return null;
      }
      const name = callee.property.name;
      if (callee.object.type === "Identifier" && Object.hasOwn(STATICS, callee.object.name)) {
        const owner = STATICS[callee.object.name];
        return Object.hasOwn(owner, name) ? owner[name](...args()) : null;
      }
      return callMethod(evaluate(callee.object, scope), name, args());
    }
    case "UnaryExpression": {
      const value = evaluate(node.argument, scope);
      return { "-": -value, "+": +value, "!": !value }[node.operator] ?? null;
    }
    case "BinaryExpression":
    case "LogicalExpression": {
      const left = evaluate(node.left, scope);
      if (node.operator === "&&") {
        return left ? evaluate(node.right, scope) : left;
      }
      if (node.operator === "||") {
        return left ? left : evaluate(node.right, scope);
      }
      return BINARY[node.operator]?.(left, evaluate(node.right, scope)) ?? null;
    }
    case "ConditionalExpression":
      return evaluate(evaluate(node.test, scope) ? node.consequent : node.alternate, scope);
    case "ArrayExpression":
      return node.elements.map((element) => evaluate(element, scope));
    case "ObjectExpression":
      return Object.fromEntries(
        node.properties.map((property) => [
          property.key.name ?? property.key.value,
          evaluate(property.value ?? property.key, scope),
        ]),
      );
    default:
      return null;
  }
}

/**
 * An expression as a function of its names; one that does not parse throws with its text.
 *
 * Example: compile("d.a * 2")({ d: { a: 3 } }) -> 6.
 */
export function compile(source) {
  let tree = compiled.get(source);
  if (!tree) {
    try {
      tree = jsep(source.replace(/\bnew\s+Date\b/g, "Date"));
    } catch (error) {
      throw new Error(`${error.message}: ${source}`);
    }
    compiled.set(source, tree);
  }
  return (scope) => evaluate(tree, scope);
}
