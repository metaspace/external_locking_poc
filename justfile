
bench:
    #!/usr/bin/env bash
    cargo build --release --bin bench
    hyperfine --export-markdown results.md \
      "./target/release/bench internal" \
      "./target/release/bench external" \
      "./target/release/bench both"
    hyperfine --export-markdown results-work.md \
      "./target/release/bench --do-work internal" \
      "./target/release/bench --do-work external" \
      "./target/release/bench --do-work both"
