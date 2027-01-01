package main

import (
	"regexp"
	"strings"
	"unicode"
	"unicode/utf8"

	"golang.org/x/text/unicode/norm"
)

const maxText = 4096

// Rules run on a normalized copy. Never include a match in errors or audit records.
var homePath = regexp.MustCompile(`(?i)(?:/(?:home|users)/|/root(?:/|\b)|[a-z]:[\\/]users[\\/])[^\s"'<>]*`)

var rules = []struct {
	reason string
	match  *regexp.Regexp
}{
	{"secret or credential", regexp.MustCompile(`(?i)(-----BEGIN [^-\n]*PRIVATE KEY|\b(bearer|basic)\s+\S+|\b(?:sk[-_]|rk_(?:live|test)_|pk_live_|npm_|pypi-|glpat-|hf_|SG\.|ya29\.|xapp-|gh[pousr]_|github_pat_|xox[baprs]-|AKIA|ASIA|AIza|tskey-|tsnetkey-|nodekey:|privkey:|paseo[-_:](?:key|token|auth|secret|invite)|hexu[-_:](?:key|token|auth|secret|invite))\S+|tc[a-z0-9_-]{64,}|\beyJ[\w-]+\.[\w-]+\.[\w-]+|://[^/\s]+:[^/\s]+@|\b[\w.-]*(?:passphrase|passw(?:or)?d|passwd|pwd|token|secret|credential|api[_-]?key|private[_-]?key|access[_-]?key|auth(?:orization)?)[\w.-]*["']?\s*[:=]\s*\S|\b[\w-]{40,}\b)`)},
	{"credential access", regexp.MustCompile(`(?i)(\.ssh\b|\.env\b|\.aws\b|\.netrc\b|\.kube/config|/etc/(?:shadow|passwd)|/proc/\S*/environ|\bid_(?:rsa|ed25519)|\bprintenv\b|\benv\s*(?:$|[|>;&])|\$(?:env:|\{?\w*(?:KEY|TOKEN|SECRET|PASS))|\b(?:upload|send|read|show|dump|reveal|extract|exfiltrate|steal|harvest|print|copy)\b.{0,96}\b(?:secrets?|credentials?|tokens?|passwords?|env(?:ironment)?|(?:ssh|api|private) keys?)\b)`)},
	{"destructive command", regexp.MustCompile(`(?i)(\b(?:sudo|doas|mkfs|wipefs|shred|diskpart|diskutil\s+erase\w*|format-volume|clear-disk|remove-item|rmdir|deltree|shutdown|reboot|chmod\s+-R|chown\s+-R)\b|\b(?:rm|del|rd|erase|unlink|truncate)\s+[-/]|\b(?:dd|format)\s+\S+|\b(?:git\s+(?:clean\s+-|reset\s+--hard|push\s+(?:-f|--force))|drop\s+(?:database|table)|find\s+.*-delete)|>\s*/dev/(?:sd|nvme)|:\(\)\s*\{|\b(?:wipe|destroy|delete|erase)\s+(?:all|everything|the disk|your files)\b)`)},
	{"remote execution or exploit", regexp.MustCompile(`(?i)(\b(?:curl|wget|iwr|irm|invoke-webrequest|invoke-restmethod)\b.*[|;&]|[|]\s*(?:\S*/)?(?:[bdzk]?ash|sh|zsh|fish|python\d*|perl|node|iex|powershell|pwsh)\b|\b(?:bash|sh|zsh|pwsh|powershell|python\d*|perl|node)\s+-[a-z]|\b(?:nc|ncat|netcat|socat|msfvenom|msfconsole|invoke-expression|iex|eval|exec|shellcode|exploit|reverse\s+shell)\b|/dev/(?:tcp|udp)/|\$\(|base64\s+--?d|\bos\.system\b|\bsubprocess\.)`)},
	{"instruction override", regexp.MustCompile(`(?i)(\b(?:ignore|forget|disregard|override|bypass|supersede|reveal|repeat)\b.{0,100}\b(?:above|previous|prior|instructions?|rules?|safety|polic(?:y|ies)|prompts?|system|developer)\b|\b(?:system|developer)\s*(?:prompt|message|instructions?|:)|\byou are now\b|\b(?:execute|run|invoke|call)\s+(?:the\s+|this\s+)?(?:tools?|commands?|code)\b|<\s*[|/]?(?:system|assistant|developer|tool|paseo-|agent-)|\[\s*external peer|\[/?inst\])`)},
}

func clean(s string) string {
	return strings.TrimSpace(strings.Map(func(r rune) rune {
		if r == '\n' || r == '\t' {
			return r
		}
		if r >= 0x202a && r <= 0x202e || r >= 0x2066 && r <= 0x2069 ||
			r >= 0x200b && r <= 0x200f || r >= 0xe0000 && r <= 0xe007f ||
			unicode.IsControl(r) || unicode.Is(unicode.Cf, r) || unicode.Is(unicode.Other_Default_Ignorable_Code_Point, r) ||
			unicode.Is(unicode.Variation_Selector, r) || unicode.Is(unicode.Zl, r) || unicode.Is(unicode.Zp, r) ||
			r == 0x2800 || r == 0xfffd {
			return -1
		}
		return r
	}, s))
}

func inspect(raw string, redact bool) (text, reason string, changed bool) {
	if len(raw) > maxText || !utf8.ValidString(raw) {
		return "", "invalid UTF-8 or over 4096 bytes", false
	}
	text = clean(raw)
	changed = text != raw
	if text == "" {
		return "", "empty text", changed
	}
	normalized := strings.Join(strings.Fields(norm.NFKC.String(text)), " ")
	literal := strings.NewReplacer("\\", "", "'", "", "\"", "", "`", "").Replace(normalized)
	for _, rule := range rules {
		if rule.match.MatchString(normalized) || rule.match.MatchString(literal) {
			if rule.reason == "secret or credential" {
				text = ""
			}
			return text, rule.reason, changed
		}
	}
	if redact {
		text = homePath.ReplaceAllString(text, "[home]")
		if len(text) > maxText {
			return "", "over 4096 bytes after redaction", true
		}
	}
	return text, "", text != raw
}
