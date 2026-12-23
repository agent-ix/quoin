/* Conditions of different decisions that stand close together. */
static int two(int x, int y) { return x + y; }
int both(int a, int b) {
  int x = 0;
  if (a) x = b ? 1 : 2;
  if (b)
    x += two(a ? 1 : 0, b ? 2 : 3);
  while (x > 9) x -= a ? 4 : 5;
  x += (a ? 1 : 2) + (b ? 3 : 4);
  switch (x) {
  case 1:
  case 2:
    break;
  default:
    break;
  }
  return x;
}
