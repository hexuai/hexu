package main

import (
	"errors"
	"maps"
	"regexp"
	"strconv"
	"time"

	"tailscale.com/types/key"
)

const (
	reader  = "read-only"
	writer  = "read-write"
	maxKeys = 256
)

type settings struct {
	Admission   string            `json:"admission"`
	Locked      bool              `json:"locked"`
	Frozen      bool              `json:"frozen"`
	MaxPeers    int               `json:"maxPeers"`
	TTL         string            `json:"ttl"`
	AgentAccess string            `json:"agentAccess"`
	ShareInvite bool              `json:"shareInvite"`
	RedactHome  bool              `json:"redactHome"`
	Roles       map[string]string `json:"roles"`
}

func defaults() settings {
	return settings{Admission: "approval", MaxPeers: 8, TTL: "2h", AgentAccess: "off", RedactHome: true, Roles: map[string]string{}}
}

var durations = map[string]time.Duration{"off": 0, "30m": 30 * time.Minute, "2h": 2 * time.Hour, "8h": 8 * time.Hour, "24h": 24 * time.Hour}
var publicKey = regexp.MustCompile("^[a-f0-9]{64}$")

func roleOK(role string) bool { return role == reader || role == writer }

func (g settings) valid() bool {
	_, ok := durations[g.TTL]
	if !ok || g.MaxPeers < 1 || g.MaxPeers > maxPeers || g.Roles == nil || len(g.Roles) > maxKeys ||
		(g.Admission != "approval" && g.Admission != "allowlist" && g.Admission != "open") ||
		(g.AgentAccess != "off" && !roleOK(g.AgentAccess)) {
		return false
	}
	for id, role := range g.Roles {
		if !publicKey.MatchString(id) || !roleOK(role) {
			return false
		}
	}
	return true
}

// Tailcat calls this once per new key. Check again under the same lock at
// hello because established tunnels can open more streams after policy changes.
func (b *board) allow(s *session, k key.NodePublic) bool {
	b.store.mu.Lock()
	defer b.store.mu.Unlock()
	if !b.canJoin(s, k.UntypedHexString()) {
		return false
	}
	if s.admitted[k] {
		return true
	}
	if len(s.admitted) >= 64 || !s.admission.Allow() {
		return false
	}
	s.admitted[k] = true
	return true
}

func (b *board) canJoin(s *session, id string) bool {
	if b.live != s || s.ctx.Err() != nil || b.Bans[id] || s.blocked[id] {
		return false
	}
	return b.Guard.Roles[id] != "" || (!b.Guard.Locked && b.Guard.Admission != "allowlist")
}

func (b *board) armTTL() {
	s := b.live
	if s == nil {
		return
	}
	if s.timer != nil {
		s.timer.Stop()
	}
	ttl := durations[b.Guard.TTL]
	s.expires = time.Time{}
	if ttl == 0 {
		return
	}
	deadline := s.started.Add(ttl)
	s.expires = deadline
	expire := func() {
		if b.live == s && s.expires == deadline {
			b.pause()
			b.record("auto-pause", "", "ttl")
		}
	}
	if !deadline.After(time.Now()) {
		expire()
		return
	}
	s.timer = time.AfterFunc(time.Until(deadline), func() {
		b.store.mu.Lock()
		defer b.store.mu.Unlock()
		expire()
	})
}

func (b *board) drop(id string) {
	s := b.live
	if s == nil {
		return
	}
	if p := s.peers[id]; p != nil {
		delete(s.peers, id)
		p.Close()
		if s.server != nil {
			s.server.DisconnectClient(p.key)
		}
	}
}

func (b *board) lockdown() error {
	active := b.live != nil
	b.pause()
	b.messages = nil
	b.review = nil
	b.Guard.Locked = true
	b.Guard.Roles = map[string]string{}
	b.Guard.AgentAccess = "off"
	b.Guard.ShareInvite = false
	b.Subs = map[string]bool{}
	if !b.record("lockdown", "", "") || b.store.save() != nil {
		return storageError
	}
	// The old session is already unreachable. A new listener gets fresh keys.
	if active {
		b.start("")
	}
	return nil
}

func (b *board) configure(r request) error {
	g := b.Guard
	s := b.live
	if b.Mode != "host" && r.Action != "ttl" && r.Action != "agents" && r.Action != "invite" && r.Action != "redact" {
		return errors.New("Host only.")
	}
	invalid := errors.New("Invalid board setting.")
	reason, auditPeer := "", ""
	switch r.Action {
	case "lockdown":
		return b.lockdown()
	case "lock":
		if r.Enabled == nil {
			return invalid
		}
		g.Locked = *r.Enabled
	case "freeze":
		if r.Enabled == nil {
			return invalid
		}
		g.Frozen = *r.Enabled
	case "redact":
		if r.Enabled == nil {
			return invalid
		}
		g.RedactHome = *r.Enabled
	case "invite":
		if r.Enabled == nil || (*r.Enabled && g.AgentAccess == "off") {
			return invalid
		}
		g.ShareInvite = *r.Enabled
	case "agents":
		g.AgentAccess = r.AgentAccess
		if g.AgentAccess == "off" {
			g.ShareInvite = false
		}
		reason = g.AgentAccess
	case "ttl":
		g.TTL = r.TTL
		reason = g.TTL
	case "cap":
		if s != nil && len(s.peers) > r.MaxPeers {
			return errors.New("Disconnect peers before lowering the cap.")
		}
		g.MaxPeers = r.MaxPeers
		reason = strconv.Itoa(g.MaxPeers)
	case "admission":
		if g.Admission == r.Admission {
			return nil
		}
		g.Admission = r.Admission
		reason = g.Admission
	case "approve", "role", "preapprove", "revoke", "kick", "ban":
		if !publicKey.MatchString(r.Peer) {
			return invalid
		}
		auditPeer = r.Peer
		var p *peer
		if s != nil {
			p = s.peers[r.Peer]
		}
		if p == nil && r.Action != "preapprove" && r.Action != "revoke" && r.Action != "ban" {
			return errors.New("Peer disconnected.")
		}
		g.Roles = maps.Clone(g.Roles)
		switch r.Action {
		case "ban":
			if len(b.Bans) >= maxKeys && !b.Bans[r.Peer] {
				b.pause()
				return errors.New("Ban limit reached. Board paused. Start a new board.")
			}
			b.Bans[r.Peer] = true
			delete(g.Roles, r.Peer)
		case "revoke":
			delete(g.Roles, r.Peer)
		case "kick":
		default:
			if b.Bans[r.Peer] || !roleOK(r.Role) || (r.Action == "approve" && p.role != "") ||
				(r.Action == "role" && p.role == "") || (r.Action == "preapprove" && p != nil) {
				return invalid
			}
			if g.Locked && g.Roles[r.Peer] == "" && (p == nil || p.role == "") {
				return errors.New("Unlock joins first.")
			}
			g.Roles[r.Peer] = r.Role
			reason = r.Role
		}
	default:
		return invalid
	}
	if !g.valid() {
		return invalid
	}
	if r.Enabled != nil {
		if *r.Enabled {
			reason = "on"
		} else {
			reason = "off"
		}
	}
	previous := b.Guard
	b.Guard = g
	if g.AgentAccess == "off" {
		b.pending = nil
		b.Subs = map[string]bool{}
	}
	if !b.record(r.Action, auditPeer, reason) || b.store.save() != nil {
		// A failed grant must not expose even the paused board's history.
		b.Guard = previous
		b.Guard.AgentAccess = "off"
		b.Guard.ShareInvite = false
		b.pause()
		return storageError
	}
	if r.Action == "ttl" {
		b.armTTL()
	}
	if b.Mode != "host" || b.live == nil {
		return nil
	}
	for id, p := range s.peers {
		switch {
		case id == r.Peer && (r.Action == "kick" || r.Action == "ban" || r.Action == "revoke"):
			b.drop(id)
		case id == r.Peer && (r.Action == "approve" || r.Action == "role"):
			pending := p.role == ""
			p.role = g.Roles[id]
			if pending {
				p.send(b.hello(p))
			} else {
				p.send(b.access(p))
			}
		case r.Action == "lock" && g.Locked && p.role == "":
			b.drop(id)
		case r.Action == "admission" && g.Roles[id] == "":
			// Never convert waiting peers to writers just by changing mode.
			b.drop(id)
		case r.Action == "freeze" && p.role != "":
			p.send(b.access(p))
		}
	}
	return nil
}
