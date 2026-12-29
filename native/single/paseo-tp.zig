//! paseo-tp: Paseo in one file. It carries the programs and files of a release as a compressed
//! archive, unpacks them once and runs the bundled `paseo-tp`.
//!
//! `paseo-tp --unpack=DIR` only unpacks, into a folder that must not exist yet. `tp` installs with it.
const std = @import("std");
const Io = std.Io;
const Dir = Io.Dir;
const zstd = std.compress.zstd;

const payload = @embedFile("payload");
/// Names the payload, so that another build unpacks beside the running one.
const id = std.mem.trimEnd(u8, @embedFile("payload-id"), "\n");
const windows = @import("builtin").os.tag == .windows;
const program = if (windows) "paseo-tp.exe" else "paseo-tp";
const unpack_flag = "--unpack=";

pub fn main(init: std.process.Init) !void {
    const arena = init.arena.allocator();
    const args = try init.minimal.args.toSlice(arena);
    if (args.len == 2 and std.mem.startsWith(u8, args[1], unpack_flag)) {
        const dir = args[1][unpack_flag.len..];
        unpack(init.io, arena, dir) catch |err| std.process.fatal("cannot unpack into {s}: {t}", .{ dir, err });
        return;
    }

    const parent = dataFolder(arena, init.environ_map) orelse std.process.fatal("no home folder to unpack into: set PASEO_TP_DIR", .{});
    const dir = try std.fs.path.join(arena, &.{ parent, id });
    const paseo = try std.fs.path.join(arena, &.{ dir, program });
    Dir.cwd().access(init.io, paseo, .{}) catch |missing| {
        if (missing != error.FileNotFound) std.process.fatal("{s}: {t}", .{ paseo, missing });
        unpack(init.io, arena, dir) catch |err| {
            // Another start may have been first.
            Dir.cwd().access(init.io, paseo, .{}) catch std.process.fatal("cannot unpack into {s}: {t}", .{ dir, err });
        };
    };

    const argv = try arena.dupe([]const u8, @ptrCast(args));
    argv[0] = paseo;
    if (!windows) std.process.fatal("{s}: {t}", .{ paseo, std.process.replace(init.io, .{ .argv = argv }) });
    var child = std.process.spawn(init.io, .{ .argv = argv }) catch |err| std.process.fatal("{s}: {t}", .{ paseo, err });
    switch (try child.wait(init.io)) {
        .exited => |code| std.process.exit(code),
        else => std.process.exit(1),
    }
}

/// Where a file started by hand keeps its programs. Not the cache: a daemon runs from there.
fn dataFolder(arena: std.mem.Allocator, env: *const std.process.Environ.Map) ?[]const u8 {
    if (set(env, "PASEO_TP_DIR")) |dir| return dir;
    const base = set(env, if (windows) "LOCALAPPDATA" else "XDG_DATA_HOME") orelse
        std.fs.path.join(arena, &.{ set(env, "HOME") orelse return null, ".local", "share" }) catch return null;
    return std.fs.path.join(arena, &.{ base, "paseo-tp" }) catch null;
}

fn set(env: *const std.process.Environ.Map, name: []const u8) ?[]const u8 {
    const value = env.get(name) orelse return null;
    return if (value.len > 0) value else null;
}

/// Unpacks beside `path` and then renames, so that `path` is either missing or complete.
fn unpack(io: Io, arena: std.mem.Allocator, path: []const u8) !void {
    const cwd = Dir.cwd();
    if (cwd.access(io, path, .{})) return error.PathAlreadyExists else |err| if (err != error.FileNotFound) return err;
    var random: [8]u8 = undefined;
    io.random(&random);
    const stage = try std.fmt.allocPrint(arena, "{s}.{x}", .{ path, &random });
    errdefer cwd.deleteTree(io, stage) catch {};
    {
        var dir = try cwd.createDirPathOpen(io, stage, .{});
        defer dir.close(io);
        var input: Io.Reader = .fixed(payload);
        // Each time the buffer is full, its last window moves to the front. With room for one block
        // only, that would be 8 MB for every 128 KB.
        const buffer = try arena.alloc(u8, 8 * zstd.default_window_len);
        var files: zstd.Decompress = .init(&input, buffer, .{});
        try extract(io, arena, dir, &files.reader);
        // Elsewhere the archive has `paseo` as a symbolic link, which needs a privilege on Windows.
        if (windows) try dir.copyFile(program, dir, "paseo.exe", io, .{});
    }
    try cwd.rename(stage, cwd, path, io);
}

/// `std.tar.extract` writes 1 KB at a time, which takes most of the time here.
fn extract(io: Io, arena: std.mem.Allocator, dir: Dir, archive: *Io.Reader) !void {
    var name: [Dir.max_path_bytes]u8 = undefined;
    var link: [Dir.max_path_bytes]u8 = undefined;
    const buffer = try arena.alloc(u8, 1 << 20);
    var entries: std.tar.Iterator = .init(archive, .{ .file_name_buffer = &name, .link_name_buffer = &link });
    while (try entries.next()) |entry| switch (entry.kind) {
        .directory => try dir.createDirPath(io, entry.name),
        .sym_link => try dir.symLink(io, entry.link_name, entry.name, .{}),
        .file => {
            var file = try dir.createFile(io, entry.name, .{
                .exclusive = true,
                .permissions = if (Io.File.Permissions.has_executable_bit and entry.mode & 0o100 != 0) .executable_file else .default_file,
            });
            defer file.close(io);
            var writer = file.writer(io, buffer);
            try entries.streamRemaining(entry, &writer.interface);
            try writer.interface.flush();
        },
    };
}
