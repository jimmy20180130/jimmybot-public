const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** Keys follow the official version; a local value that differs from the previous official version (base) was edited by the user and stays */
function mergeJson(official, local, base) {
    if (isObject(official)) return Object.fromEntries(Object.entries(official).map(([key, value]) => [key, mergeJson(value, local?.[key], base?.[key])]));
    return local !== undefined && !isObject(local) && !same(local, base) ? local : official;
}

module.exports = { mergeJson };
