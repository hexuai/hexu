package main

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"
)

type store struct {
	mu       sync.Mutex
	dir      string
	boards   map[string]*board
	cooldown map[string]time.Time
}

type board struct {
	ID      string          `json:"id"`
	Scope   string          `json:"scope"`
	Owner   string          `json:"owner"`
	Mode    string          `json:"mode"`
	HostKey string          `json:"hostKey,omitempty"`
	Policy  string          `json:"policy"`
	Subs    map[string]bool `json:"subscriptions"`
	Bans    map[string]bool `json:"bans"`

	store            *store
	live             *session
	status           string
	messages, review []message
	audit            []event
	pending          map[string]int
	seq              int
}

type message struct {
	Seq    int    `json:"seq"`
	Source string `json:"source"`
	Text   string `json:"text"`
	Filter string `json:"filter"`
	At     int64  `json:"at"`
}
type event struct {
	Board  string `json:"board"`
	At     int64  `json:"at"`
	Action string `json:"action"`
	Peer   string `json:"peer,omitempty"`
	Reason string `json:"reason,omitempty"`
}

func openStore(dir string) (*store, error) {
	m := &store{dir: dir, boards: map[string]*board{}, cooldown: map[string]time.Time{}}
	data, err := os.ReadFile(filepath.Join(dir, "boards-v1.json"))
	if errors.Is(err, os.ErrNotExist) {
		return m, nil
	}
	if err != nil {
		return nil, err
	}
	if err = json.Unmarshal(data, &m.boards); err != nil || m.boards == nil {
		return nil, errors.New("invalid board data")
	}
	for id, b := range m.boards {
		if b == nil || b.ID != id || b.Owner == "" || b.Subs == nil || b.Bans == nil {
			return nil, errors.New("invalid board")
		}
		b.store = m
		b.pause()
	}
	return m, nil
}

func (m *store) save() error {
	data, err := json.Marshal(m.boards)
	if err != nil {
		return err
	}
	f, err := os.CreateTemp(m.dir, ".boards-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	_, err = f.Write(data)
	if e := f.Close(); err == nil {
		err = e
	}
	if err != nil {
		return err
	}
	return os.Rename(f.Name(), filepath.Join(m.dir, "boards-v1.json"))
}

func retain[T any](items []T, item T, n int) []T {
	if len(items) >= n {
		items = items[1:]
	}
	return append(items, item)
}

// Rotate private, content-free audit logs. Fail closed if decisions cannot be logged.
func (b *board) record(action, peer, reason string) bool {
	e := event{b.ID, time.Now().UnixMilli(), action, peer, reason}
	b.audit = retain(b.audit, e, 50)
	path := filepath.Join(b.store.dir, "audit.jsonl")
	if info, err := os.Stat(path); err == nil && info.Size() >= 8<<20 {
		if os.Rename(path, path+".1") != nil {
			b.pause()
			return false
		}
	}
	f, err := os.OpenFile(path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0600)
	if err == nil {
		err = json.NewEncoder(f).Encode(e)
		if e := f.Close(); err == nil {
			err = e
		}
	}
	if err != nil {
		b.pause()
		b.status = "audit error"
		return false
	}
	return true
}

func (b *board) add(source, text, reason string, changed bool) message {
	b.seq++
	if reason == "" {
		reason = "passed"
	}
	if changed {
		reason += " (sanitized)"
	}
	return message{b.seq, source, text, reason, time.Now().UnixMilli()}
}

func (b *board) receive(peer, raw string) string {
	text, reason, changed := inspect(raw)
	msg := b.add("[EXTERNAL PEER: "+peer+"]", text, reason, changed)
	if reason != "" {
		if b.Policy == "quarantine" && text != "" {
			if b.record("quarantine", peer, msg.Filter) {
				b.review = retain(b.review, msg, 16)
				return "quarantined"
			}
		} else {
			b.record("refuse", peer, msg.Filter)
		}
		return "refused"
	}
	if !b.record("receive", peer, msg.Filter) {
		return "refused"
	}
	b.messages = retain(b.messages, msg, 100)
	if b.pending == nil {
		b.pending = map[string]int{}
	}
	for agent := range b.Subs {
		b.pending[agent]++
	}
	if b.Mode == "host" {
		b.broadcast(msg)
	}
	return "posted"
}

type request struct {
	Action, ID, Scope, Workspace, Project, Agent, Text, TailcatID, Peer, Policy string
	Consent                                                                     bool
	Seq                                                                         int
}

func (b *board) visible(r request) bool {
	return b.Owner != "" && (b.Scope == "workspace" && b.Owner == r.Workspace || b.Scope == "project" && b.Owner == r.Project)
}

type result = map[string]any

func (b *board) view(r request, detail bool) result {
	id := ""
	peers := []string{}
	if b.live != nil {
		id = b.live.id
		for k := range b.live.peers {
			peers = append(peers, k+" "+b.live.peers[k].name)
		}
		slices.Sort(peers)
	}
	out := result{"id": b.ID, "mode": b.Mode, "scope": b.Scope, "status": b.status, "policy": b.Policy, "subscribed": b.Subs[r.Agent]}
	if detail && r.Action != "read" {
		out["tailcatId"] = id
		out["peers"] = peers
		if r.Agent == "" {
			out["review"] = b.review
			out["audit"] = b.audit
		}
	}
	if r.Action == "read" || r.Action == "view" {
		msgs := []message{}
		for _, msg := range b.messages {
			if msg.Seq > r.Seq {
				msgs = append(msgs, msg)
			}
		}
		if len(msgs) > 20 {
			if r.Seq > 0 {
				msgs = msgs[:20]
			} else {
				msgs = msgs[len(msgs)-20:]
			}
		}
		out["messages"] = msgs
	}
	return out
}

func (m *store) create(r request) (result, error) {
	if !r.Consent {
		return nil, errors.New("Confirm the sharing warning first.")
	}
	if len(m.boards) >= 16 {
		return nil, errors.New("Stop a board before adding another.")
	}
	owner := r.Workspace
	if r.Scope == "project" {
		owner = r.Project
	} else if r.Scope != "workspace" {
		owner = ""
	}
	if owner == "" {
		return nil, errors.New("Select an available scope.")
	}
	var id [12]byte
	rand.Read(id[:])
	b := &board{store: m, ID: hex.EncodeToString(id[:]), Mode: r.Action, Scope: r.Scope, Owner: owner, Policy: "block", Subs: map[string]bool{}, Bans: map[string]bool{}}
	if r.Action == "join" {
		ci, err := parseID(r.TailcatID)
		if err != nil {
			return nil, err
		}
		b.HostKey = ci.ServerPublic.UntypedHexString()
	}
	m.boards[b.ID] = b
	if !b.record(r.Action, "", r.Scope) || m.save() != nil {
		delete(m.boards, b.ID)
		return nil, storageError
	}
	b.start(r.TailcatID)
	return b.view(r, true), nil
}

var storageError = errors.New("Cannot save board data. Check plugin storage.")

func (m *store) control(r request) (result, error) {
	if r.Action == "archive" || r.Action == "forget" {
		for _, b := range m.boards {
			if r.Action == "archive" && b.Scope == "workspace" && b.Owner == r.Workspace {
				b.pause()
				b.record("archive", "", "")
			}
			if r.Action == "forget" {
				delete(b.Subs, r.Agent)
				delete(b.pending, r.Agent)
			}
		}
		if r.Action == "forget" && m.save() != nil {
			return nil, storageError
		}
		return result{"ok": true}, nil
	}
	if r.Action == "wake" {
		return m.wake(), nil
	}
	if r.Workspace == "" {
		return nil, errors.New("Select a workspace.")
	}
	if r.Action == "list" {
		rows := []result{}
		for _, b := range m.boards {
			if b.visible(r) {
				rows = append(rows, b.view(r, false))
			}
		}
		slices.SortFunc(rows, func(a, b result) int { return strings.Compare(a["id"].(string), b["id"].(string)) })
		return result{"boards": rows}, nil
	}
	if r.Action == "host" || r.Action == "join" {
		return m.create(r)
	}
	b := m.boards[r.ID]
	if b == nil || !b.visible(r) {
		return nil, errors.New("Board unavailable in this workspace.")
	}
	switch r.Action {
	case "inspect", "read", "view":
		return b.view(r, true), nil
	case "subscribe", "unsubscribe":
		if r.Agent == "" {
			return nil, errors.New("Agent identity required.")
		}
		old := b.Subs[r.Agent]
		if r.Action == "subscribe" {
			if !old && len(b.Subs) >= 32 {
				return nil, errors.New("Subscriber limit reached.")
			}
			b.Subs[r.Agent] = true
		} else {
			delete(b.Subs, r.Agent)
			delete(b.pending, r.Agent)
		}
		if m.save() != nil {
			if old {
				b.Subs[r.Agent] = true
			} else {
				delete(b.Subs, r.Agent)
			}
			return nil, storageError
		}
	case "post":
		text, reason, changed := inspect(r.Text)
		if reason != "" {
			b.record("outbound refusal", r.Agent, reason)
			return nil, errors.New("Blocked: " + reason + ". Send plain text without commands or credentials.")
		}
		if b.live == nil || b.live.id == "" || b.Mode == "join" && len(b.live.peers) == 0 {
			return nil, errors.New("Connect before posting.")
		}
		msg := b.add("[LOCAL]", text, "", changed)
		if !b.record("post", r.Agent, msg.Filter) {
			return nil, storageError
		}
		if !b.broadcast(msg) {
			return nil, errors.New("Peer disconnected.")
		}
		b.messages = retain(b.messages, msg, 100)
		return result{"queued": msg.Seq}, nil
	case "policy":
		if r.Policy != "block" && r.Policy != "quarantine" {
			return nil, errors.New("Unknown policy.")
		}
		old := b.Policy
		b.Policy = r.Policy
		if m.save() != nil {
			b.Policy = old
			return nil, storageError
		}
	case "dismiss":
		for i, item := range b.review {
			if item.Seq == r.Seq {
				b.review = slices.Delete(b.review, i, i+1)
				break
			}
		}
	case "pause":
		b.pause()
	case "stop":
		b.pause()
		delete(m.boards, b.ID)
		if m.save() != nil {
			m.boards[b.ID] = b
			return nil, storageError
		}
	case "rotate", "resume":
		if !r.Consent {
			return nil, errors.New("Confirm the sharing warning first.")
		}
		if b.Mode == "join" {
			ci, err := parseID(r.TailcatID)
			if err != nil || r.Action != "resume" || ci.ServerPublic.UntypedHexString() != b.HostKey {
				return nil, errors.New("Host changed. Join as a new board.")
			}
		}
		b.start(r.TailcatID)
	case "kick", "ban":
		s := b.live
		if s == nil || s.server == nil || s.peers[r.Peer] == nil {
			return nil, errors.New("Peer disconnected.")
		}
		p := s.peers[r.Peer]
		if r.Action == "ban" {
			if len(b.Bans) >= 256 {
				return nil, errors.New("Ban limit reached. Rotate the ID.")
			}
			b.Bans[r.Peer] = true
			s.gate.Lock()
			s.denied[r.Peer] = true
			s.gate.Unlock()
			if m.save() != nil {
				b.pause()
				return nil, storageError
			}
		}
		delete(s.peers, r.Peer)
		p.Close()
		s.server.DisconnectClient(p.key)
	default:
		return nil, errors.New("Unknown action.")
	}
	if !b.record(r.Action, r.Agent+r.Peer, r.Policy) {
		return nil, storageError
	}
	return result{"ok": true}, nil
}

// A local poll consumes counts only. No peer-controlled text enters an agent turn.
func (m *store) wake() result {
	now := time.Now()
	for k, until := range m.cooldown {
		if !until.After(now) {
			delete(m.cooldown, k)
		}
	}
	for _, b := range m.boards {
		for agent, count := range b.pending {
			if !b.Subs[agent] || m.cooldown[agent].After(now) {
				continue
			}
			delete(b.pending, agent)
			m.cooldown[agent] = now.Add(5 * time.Minute)
			return result{"agent": agent, "board": b.ID, "count": count, "scope": b.Scope, "owner": b.Owner}
		}
	}
	return result{}
}
