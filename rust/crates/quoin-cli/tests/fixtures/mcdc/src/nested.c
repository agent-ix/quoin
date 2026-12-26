static int id(int v) { return v; }
int both(int a, int b) {
  if (id(a ? 1 : 0) && b > 0) {
    return 1;
  }
  return 0;
}
