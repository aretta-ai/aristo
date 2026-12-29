const math = {
  // @aristo intent("Squares the input")
  square(n) { return n * n; },

  // @aristo intent("Preserves the sign")
  cube: n => n ** 3,
};

// @aristo intent("Uses integer addition")
const add = function (x, y) { return x + y; };

// @aristo intent("Reads the old value before updating")
function bump(item) { return item.value++; }
