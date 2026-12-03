#!/usr/bin/env python3
"""Compare Liminal's reading of a PGN file with python-chess's, move by move.

Usage: python-chess-diff.py <path to lim> <file.pgn>

For every main-line move of every game it compares the canonical SAN, the UCI
move and the position after it (FEN without the halfmove clock, which the
rules engine caps at 100). It prints the first differences and a count.
"""
import re
import subprocess
import sys

import chess
import chess.pgn

lim, path = sys.argv[1], sys.argv[2]
tree = subprocess.run([lim, "compile", path, "--to", "tree"], capture_output=True, text=True)
diagnostics = [line for line in tree.stderr.splitlines() if line]
move = re.compile(r'^    chess\.move \d+\.\.\d+ \d+\.+ (\S+)(?: san=(\S+) uci=(\S+) fen="([^"]*)"| NOT PLAYED)$')
games, current = [], None
for line in tree.stdout.splitlines():
    if line.startswith("chess.game "):
        current = []
        games.append(current)
    elif line.startswith("    chess.move "):
        found = move.match(line)
        current.append(found.groups() if found else ("?", None, None, None))


def position(fen):
    fields = fen.split(" ")
    return " ".join(fields[:4] + fields[5:])


differences = moves = index = skipped = 0
with open(path, encoding="utf-8", errors="replace") as handle:
    while True:
        game = chess.pgn.read_game(handle)
        if game is None:
            break
        ours = games[index] if index < len(games) else None
        index += 1
        try:
            board = game.board()
        except ValueError:
            # python-chess refuses the game's FEN tag; Liminal reports it.
            skipped += 1
            continue
        theirs = []
        for played in game.mainline_moves():
            san = board.san(played)
            uci = board.uci(played)
            board.push(played)
            theirs.append((san, uci, position(board.fen(en_passant="legal"))))
        moves += len(theirs)
        mine = None if ours is None else [(s, u, position(f) if f else None) for _, s, u, f in ours]
        if mine != theirs:
            differences += 1
            if differences <= 5:
                site = game.headers.get("Site", "?")
                where = next((i for i, pair in enumerate(zip(mine or [], theirs)) if pair[0] != pair[1]), None)
                print(f"DIFF game {index} {site}: lengths {len(mine or [])} vs {len(theirs)}, first at {where}")
                if where is not None:
                    print("  liminal     ", mine[where])
                    print("  python-chess", theirs[where])
print(f"games={index} skipped={skipped} liminal_games={len(games)} moves={moves} different={differences} diagnostics={len(diagnostics)}")
for line in diagnostics[:5]:
    print("  ", line)
