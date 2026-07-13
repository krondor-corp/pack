.PHONY: serve build install clean

# Install dependencies
install:
	bundle install

# Port is passed in by the root Makefile (from bin/config); 4000 is the
# stand-alone default. The livereload socket rides in a separate band so
# parallel worktrees don't clash on it.
PORT ?= 4000

# Preview locally with live reload (override with PORT=)
serve:
	bundle exec jekyll serve --livereload --port $(PORT) --livereload-port $$(( 35000 + $(PORT) % 1000 ))

# Build without serving
build:
	bundle exec jekyll build

# Clean generated site
clean:
	bundle exec jekyll clean
