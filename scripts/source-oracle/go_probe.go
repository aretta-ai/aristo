// Probe declarations in a Go tree without compiling or running the package.
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}

func methods(src []byte) (*token.File, []*ast.FuncDecl) {
	files := token.NewFileSet()
	file, err := parser.ParseFile(files, "", src, parser.SkipObjectResolution)
	must(err)
	var decls []*ast.FuncDecl
	for _, decl := range file.Decls {
		if fn, ok := decl.(*ast.FuncDecl); ok {
			decls = append(decls, fn)
		}
	}
	return files.File(file.Pos()), decls
}

func receiver(expr ast.Expr) string {
	switch t := expr.(type) {
	case *ast.Ident:
		return t.Name
	case *ast.StarExpr:
		return receiver(t.X)
	case *ast.IndexExpr:
		return receiver(t.X)
	case *ast.IndexListExpr:
		return receiver(t.X)
	case *ast.ParenExpr:
		return receiver(t.X)
	}
	panic("unexpected method receiver")
}

func hash(data []byte) string { return fmt.Sprintf("sha256:%x", sha256.Sum256(data)) }

func main() {
	if len(os.Args) != 3 {
		panic("expected: <Go tree> <new directory>")
	}
	root, dest := os.Args[1], os.Args[2]
	must(os.Mkdir(dest, 0755))
	must(os.WriteFile(filepath.Join(dest, "aristo.toml"), []byte("[telemetry]\nenabled=false\n"), 0644))
	expected := map[string]any{}
	must(filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !entry.Type().IsRegular() || filepath.Ext(path) != ".go" {
			return nil
		}
		file, err := filepath.Rel(root, path)
		must(err)
		source, err := os.ReadFile(path)
		must(err)
		original, decls := methods(source)
		var out bytes.Buffer
		start, last := len(expected), 0
		for i, fn := range decls {
			pos := original.Offset(fn.Pos())
			out.Write(source[last:pos])
			fmt.Fprintf(&out, "// @aristo intent(\"probe_%[1]d\", id = \"probe_%[1]d\")\n", start+i)
			last = pos
		}
		out.Write(source[last:])
		src := out.Bytes()
		parsed, nodes := methods(src)
		if len(nodes) != len(decls) {
			panic("injection changed syntax")
		}
		for i, fn := range nodes {
			var body ast.Node = fn
			if fn.Body != nil {
				body = fn.Body
			}
			line := parsed.PositionFor(fn.Pos(), false).Line - 1
			name := fn.Name.Name
			if fn.Recv != nil {
				name = receiver(fn.Recv.List[0].Type) + "." + name
			}
			id := fmt.Sprintf("probe_%d", start+i)
			expected[id] = map[string]any{
				"file": file, "line": line, "kind": "intent", "covered_region": "function",
				"site":      fmt.Sprintf("fn %s (line %d)", name, line),
				"body_hash": hash(src[parsed.Offset(body.Pos()):parsed.Offset(body.End())]),
				"text_hash": hash([]byte(id)),
			}
		}
		path = filepath.Join(dest, file)
		must(os.MkdirAll(filepath.Dir(path), 0755))
		return os.WriteFile(path, src, 0644)
	}))
	data, err := json.Marshal(expected)
	must(err)
	must(os.WriteFile(filepath.Join(dest, "expected.json"), data, 0644))
}
