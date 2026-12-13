.PHONY: dev build docker-buildx test lint test-web verify

PLATFORMS ?= linux/amd64,linux/arm64
IMAGE_TAG ?= ssm:latest

build:
	cd web && pnpm build
	cd rust && cargo build --release -p ssm-server
	cp rust/target/release/ssm ./ssm

docker-buildx:
	docker buildx build --platform $(PLATFORMS) -t $(IMAGE_TAG) $(if $(filter true 1 yes,$(PUSH)),--push,) .

dev:
	cd rust && cargo run -p ssm-server

test:
	cd rust && cargo test --workspace

lint:
	cd rust && cargo clippy --workspace --all-targets

test-web:
	cd web && pnpm typecheck && pnpm test && pnpm build

verify: build test test-web
