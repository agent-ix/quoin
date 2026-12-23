/* A program whose only decision has one condition. */
int one(int a) {
  if (a) {
    return 1;
  }
  return 0;
}

int main(void) { return one(1) + one(0) - 1; }
