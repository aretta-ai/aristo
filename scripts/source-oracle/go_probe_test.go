package main

import "testing"

func TestReceiverAndBodyOffsets(t *testing.T) {
	src := []byte("package q\r\nfunc (ν *Box[T]) Get() T { return ν.value }\r\n")
	file, decls := methods(src)
	if len(decls) != 1 {
		t.Fatalf("got %d declarations", len(decls))
	}
	node := decls[0]
	if receiver(node.Recv.List[0].Type) != "Box" {
		t.Fatal("incorrect receiver")
	}
	body := src[file.Offset(node.Body.Pos()):file.Offset(node.Body.End())]
	if string(body) != "{ return ν.value }" {
		t.Fatalf("body %q", body)
	}
}
