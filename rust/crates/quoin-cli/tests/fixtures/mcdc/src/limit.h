/* A header whose static function not every file calls. */
// implements: FR-001-AC-1
static inline int limit_ok(int dose, int max, int lock) {
  if (dose > max || lock) {
    return 0;
  }
  return 1;
}
