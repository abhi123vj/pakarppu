# Benchmark

Compares Pakarppu with Copyous and CopyQ in private, headless GNOME Shell sessions. The real desktop, clipboard and history are
not touched. The findings are in [docs/performance-audit.md](../docs/performance-audit.md).

Needs GNOME Shell 50, Python 3 with GTK 4 bindings and Pillow, `dbus-run-session`, and Xwayland. For Copyous, download
version 2.1.2 from its GitHub releases, unpack it, and point `COPYOUS` to the folder with `metadata.json`.
For CopyQ, install the packages `copyq` and `copyq-plugins`. The runs use their own settings and history, not yours.

## Run

    cargo build --release
    bench/run.sh pakarppu 200 main

    # Several runs, three at a time: <program> <entries> <task> <label> [VAR=value ...]
    printf '%s\n' "none 0 main none" "copyous 50 main copyous" "pakarppu 50 main pakarppu" |
      COPYOUS=/path/to/copyous OUT=/tmp/bench-results bench/matrix.sh
    python3 bench/report.py /tmp/bench-results

    # CopyQ, as in the audit: main with 200 and 1000 entries, mainimg with 100, big with 5
    HW=1 bench/run.sh copyq 200 main

Repeat each line at least three times and compare medians. Do not run more than three sessions at once.

| Task | Measures |
|---|---|
| `main` | Memory, idle CPU, opening, search, paste, 100 copies |
| `mainimg` | The same with images; paste is not measured |
| `start` | Start, six openings and search. Use it to compare builds |
| `big` | A 10 MB text and a 4K picture |
| `scroll`, `scrollimg` | Smoothness of scrolling, and of enlarging a picture. Needs `MONITOR` and `APPENV=GDK_DEBUG=frames`. Not for CopyQ |
| `soak` | 1,800 copies and 60 openings. Set `LIMIT=280` |

| Variable | Meaning |
|---|---|
| `APP` | Program to test, by default `target/release/pakarppu` |
| `HW=1` | Use the real graphics card instead of software rendering |
| `COPYQ_PLATFORM` | Qt platform for CopyQ, by default `xcb`. With `wayland` it misses copies on GNOME |
| `MONITOR`, `SCALE` | Screen for the scrolling tasks, such as `MONITOR=2560x1600@165 SCALE=1.6667` |
| `APPENV` | Variables for the application, such as `APPENV=GSK_RENDERER=cairo` |

## Storage and faults

    cd bench/engine
    CARGO_TARGET_DIR=../../target/bench cargo build --release
    mkdir ~/bench-tmp      # on a real disk, not /tmp if that is in memory
    ../../target/bench/release/engine-bench ~/bench-tmp picture.png
    ../../target/bench/release/faults ~/bench-tmp/faults

## Results

`results/` has the raw data: `main`, `img`, `big`, `soak`, `soak2`, and `variants` for the comparison of changes.
`after-p1-p2` compares the build before and after the first two memory and speed changes.
`after-p3` compares leaving out the NVIDIA driver with loading it.
`copyq` compares CopyQ 13.0.0 with Pakarppu 0.2.2. CPU and memory of CopyQ include its child processes.
`renderer` compares Vulkan and Cairo one run at a time, and `renderer-parallel` with three at once and more scales.
`variants-first` is an earlier, incomplete set without all baselines. `engine.txt` and `faults.txt` are the output of the
storage and fault programs, from before the reliability fixes. In `big`, the results used a different 4K picture than the one the script now generates.

Read the `anon` values for memory. `uss` also counts program files when no second instance shares them, so it can jump
by 8 MB for no real reason.

`prototype.patch` has the changes used for the "all changes" variant. Apply it to a copy only: it shows 40 entries at
most and removes the tray and portals. It obeys `BENCH_PAGE=40` and `BENCH_TRIM=1`.
