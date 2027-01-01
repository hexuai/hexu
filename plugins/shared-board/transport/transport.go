package main

import (
	"context"
	"errors"
	"net"
	"strings"
	"sync"
	"time"

	"github.com/tailscale/tailcat"
	"golang.org/x/time/rate"
	"tailscale.com/types/key"
)

// One private virtual TCP port per Tailcat server. No host socket, proxy or RPC.
const port = 7319
const maxPeers = 16

type peer struct {
	key key.NodePublic
	net.Conn
	out        chan frame
	name       string
	subscribed bool
	done       chan struct{}
}

type session struct {
	ctx    context.Context
	cancel context.CancelFunc
	peers  map[string]*peer
	server *tailcat.Server
	id     string
	// Bound the number of keys Tailcat can admit, including peers that never dial.
	gate      sync.Mutex
	admitted  map[key.NodePublic]bool
	denied    map[string]bool
	admission *rate.Limiter
	traffic   *rate.Limiter
	limits    map[string]*rate.Limiter
}

func (s *session) allow(k key.NodePublic) bool {
	s.gate.Lock()
	defer s.gate.Unlock()
	if s.ctx.Err() != nil || s.denied[k.UntypedHexString()] {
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

func parseID(id string) (tailcat.ConnInfo, error) {
	var ci tailcat.ConnInfo
	invalid := errors.New("Paste the complete Shared Board Tailcat ID.")
	if !strings.HasPrefix(id, "tc") || len(id) > 512 {
		return ci, invalid
	}
	ci, err := tailcat.ParseAddr(tailcat.Addr(id))
	// Accept only compact addresses. Never resolve peer-supplied hostnames or relays.
	if err != nil || len(ci.Region) != 0 || ci.RegionID <= 0 || ci.PresharedKey.IsZero() ||
		ci.ServerPublic.IsZero() || ci.ServerDiscoPublic.IsZero() || string(ci.Addr()) != id {
		return ci, invalid
	}
	return ci, nil
}

func quiet(string, ...any) {}

func (b *board) start(id string) {
	b.pause()
	b.messages = nil
	b.review = nil
	ctx, cancel := context.WithCancel(context.Background())
	s := &session{ctx: ctx, cancel: cancel, peers: map[string]*peer{}, admitted: map[key.NodePublic]bool{},
		denied: map[string]bool{}, admission: rate.NewLimiter(2, 16), traffic: rate.NewLimiter(4, 20), limits: map[string]*rate.Limiter{}}
	for k := range b.Bans {
		s.denied[k] = true
	}
	b.live = s
	b.status = "connecting"
	go func() {
		defer func() {
			b.store.mu.Lock()
			defer b.store.mu.Unlock()
			if b.live == s {
				b.pause()
				b.messages = nil
				b.review = nil
				b.status = "disconnected"
				b.record("disconnected", "", "")
			}
		}()
		startup, finish := context.WithTimeout(ctx, 20*time.Second)
		defer finish()
		if b.Mode == "host" {
			b.host(startup, s)
			return
		}
		ci, err := parseID(id)
		if err != nil {
			return
		}
		c := &tailcat.Client{Server: tailcat.Addr(id), Logf: quiet}
		conn, err := c.DialTCPPort(startup, port)
		defer c.Close()
		if err != nil {
			return
		}
		defer conn.Close()
		b.store.mu.Lock()
		if b.live != s {
			b.store.mu.Unlock()
			return
		}
		b.store.mu.Unlock()
		b.follow(s, ci.ServerPublic.NodePublic, conn, id)
	}()
}

func (b *board) host(ctx context.Context, s *session) {
	region := tailcat.ConnInfo{RegionID: -1}
	if region.Expand(ctx, tailcat.ExpandForServer) != nil || len(region.Region) != 1 {
		return
	}
	srv := &tailcat.Server{Key: key.NewNode(), Region: region.Region[0], Logf: quiet, AllowClient: s.allow}
	ln, err := srv.Listen(ctx, "tcp", ":7319")
	if err != nil {
		return
	}
	defer srv.Close()
	defer ln.Close()
	ci, err := tailcat.ParseAddr(srv.TailcatAddr())
	if err != nil {
		return
	}
	ci.Region = nil
	ci.RegionID = srv.Region.RegionID
	b.store.mu.Lock()
	if b.live != s {
		b.store.mu.Unlock()
		return
	}
	s.id = string(ci.Addr())
	s.server = srv
	b.status = "hosting"
	b.store.mu.Unlock()
	go func() { <-s.ctx.Done(); ln.Close() }()
	slots := make(chan struct{}, maxPeers)
	for {
		conn, err := ln.Accept()
		if err != nil {
			return
		}
		k, ok := srv.PeerKey(conn.RemoteAddr())
		if !ok {
			conn.Close()
			continue
		}
		select {
		case slots <- struct{}{}:
			go func() {
				defer func() { <-slots }()
				defer conn.Close()
				b.serve(s, k, conn)
			}()
		default:
			conn.Close()
		}
	}
}

func (b *board) pause() {
	if s := b.live; s != nil {
		b.live = nil
		s.cancel()
		for _, p := range s.peers {
			p.Close()
		}
	}
	b.status = "paused"
	b.pending = nil
}
