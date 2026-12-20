// @aristo intent("The C boundary uses the same limit.", verify = "neural", id = "c_length", parent = "rust_length")
int valid_length(unsigned n) {
    return n <= 255;
}
