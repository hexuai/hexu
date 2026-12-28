// The errors of tp: each kind has its own exit code, listed in `tp schema`.
export const ERRORS = {
  internal: { exit_code: 1, retryable: false, description: "A failure tp does not expect; please report it." },
  usage: { exit_code: 2, retryable: false, description: "Unknown command or option, or a bad value. Nothing was changed." },
  not_found: { exit_code: 3, retryable: false, description: "Paseo is not installed, or a file or release does not exist." },
  conflict: { exit_code: 4, retryable: false, description: "bin/paseo belongs to something else, or the command would stop itself." },
  unavailable: { exit_code: 5, retryable: true, description: "GitHub could not be reached or refused the request." },
  timeout: { exit_code: 6, retryable: true, description: "The download stalled." },
  checksum: { exit_code: 7, retryable: true, description: "A file does not match its .sha256." },
  parse: { exit_code: 8, retryable: false, description: "The config file is not valid." },
  io: { exit_code: 9, retryable: false, description: "A file or process operation failed." },
  unsupported: { exit_code: 10, retryable: false, description: "The chosen sandbox does not work on this system." },
  daemon: { exit_code: 11, retryable: false, description: "The paseo daemon command failed." },
  locked: { exit_code: 12, retryable: true, description: "Another tp is changing the installation." },
};
export type ErrorKind = keyof typeof ERRORS;

export class TpError extends Error {
  kind: ErrorKind;
  hint: string | undefined;
  constructor(kind: ErrorKind, message: string, hint?: string) {
    super(message);
    this.kind = kind;
    this.hint = hint;
  }
}

export function fail(kind: ErrorKind, message: string, hint?: string): never {
  throw new TpError(kind, message, hint);
}
