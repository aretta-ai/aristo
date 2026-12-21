namespace Shop {
    // @aristo intent("point")
    public record Point(int X);

    partial class Cart {
        // @aristo intent("constructor")
        public Cart(int n) { N = n; }
        // @aristo intent("property")
        public int N { get; init; }
        // @aristo intent("expression")
        int Read(int n) => n + 1;
        int Read(string text) {
            /* // @aristo intent("block") */
            const string decoy = """
                // @aristo intent("string")
                """;
            // @aristo intent("local")
            int Len(string s) => s.Length;
            // @aristo intent("statement")
            return Len(text);
        }
        // @aristo assume("query")
        IEnumerable<int> Filter(int[] ns) => from n in ns where n > 0 select n;
    }
}
