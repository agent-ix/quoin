int both(int a, int b);
int either(int a, int b) { return a || b; }
int main(void) { return both(1, 1) + either(0, 1) > 5; }
