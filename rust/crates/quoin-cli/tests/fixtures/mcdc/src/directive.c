int both(int a, int b) {
  if (a > 0
#ifdef NEVER_DEFINED
      || a < -1;
#endif
      && b > 0) {
    return 1;
  }
  return 0;
}
