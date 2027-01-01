package main

import (
	"bufio"
	"encoding/json"
	"io"
	"log"
	"os"
)

// Private pipe protocol. Inherited stdin closing ends every Tailcat session.
func main() {
	log.SetOutput(io.Discard)
	if len(os.Args) != 2 {
		os.Exit(2)
	}
	m, err := openStore(os.Args[1])
	if err != nil {
		os.Exit(1)
	}
	scan := bufio.NewScanner(os.Stdin)
	enc := json.NewEncoder(os.Stdout)
	for scan.Scan() {
		var r request
		if json.Unmarshal(scan.Bytes(), &r) != nil {
			return
		}
		m.mu.Lock()
		out, err := m.control(r)
		if err != nil {
			out = result{"error": err.Error()}
		}
		data, err := json.Marshal(out)
		m.mu.Unlock()
		if err != nil || enc.Encode(json.RawMessage(data)) != nil {
			return
		}
	}
}
