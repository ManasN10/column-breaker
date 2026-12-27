PY := .venv/bin/python
BIN := target/release/column-breaker

.PHONY: setup verify build demo corpus label public bench readme release-check clean-data

setup: ## Rust tools, Python with dbt, git hooks
	rustup component add clippy rustfmt
	test -x $(PY) || python3 -m venv .venv
	$(PY) -m pip install --quiet --disable-pip-version-check -r requirements-dev.txt
	cargo fetch

build:
	cargo build --release

verify: build ## Format, lint, unit and snapshot tests, all 60 corpus cases
	cargo fmt --check
	$(PY) -m ruff check scripts tests
	$(PY) -m ruff format --check scripts tests
	cargo clippy --all-targets -- -D warnings
	cargo test --quiet
	$(PY) tests/test_comment.py
	$(PY) scripts/run_corpus.py > /dev/null

demo: build ## Break a column in Jaffle Shop and print the comment
	$(PY) scripts/demo.py

label: ## Rebuild every corpus label with real dbt builds
	$(PY) scripts/label_corpus.py

corpus: build label ## Accuracy against fresh `dbt build` labels
	$(PY) scripts/run_corpus.py --write results/corpus.json

public: build ## Parse rate and mutation check on pinned public projects
	$(PY) scripts/public_projects.py

bench: build ## Time a 500-model project
	$(PY) scripts/make_big_project.py

readme: ## Copy measured numbers from results/ into the README
	$(PY) scripts/readme_numbers.py --write

release-check: ## Everything again from a fresh clone, plus README and secret checks
	scripts/release_check.sh

clean-data: ## List rebuilt data with sizes, then delete it. Results and fixtures stay
	@if [ -d data ]; then du -sh data/* data; rm -rf data; else echo "data/ is already empty"; fi
