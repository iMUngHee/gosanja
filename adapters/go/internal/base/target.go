package base

import (
	"context"
	"slices"
	"strings"

	"gosanja/adapters/go/internal/env"
)

// selectBuild finds the platform and the tags the layers show. vars is the environment of the go
// command's own platform. The go command takes any pair of names for a platform and then selects
// files for one that does not exist, so the caller's is looked up in its list.
func selectBuild(ctx context.Context, cfg Config, goTool string, vars []string) (env.Build, error) {
	for _, tag := range cfg.Tags {
		// The go command takes such a name too, and no //go:build line can hold it.
		if strings.ContainsAny(tag, "+/-") {
			return env.Build{}, fail("features-unsupported", "%s is no name of a build tag", tag)
		}
	}
	if cfg.Target == "" {
		words, err := goWords(ctx, cfg, goTool, vars, "env", "GOOS", "GOARCH")
		if err != nil {
			return env.Build{}, err
		}
		if len(words) != 2 {
			return env.Build{}, fail("toolchain-missing", "go env GOOS GOARCH printed %q", words)
		}
		return env.Build{GOOS: words[0], GOARCH: words[1], Tags: cfg.Tags}, nil
	}
	platforms, err := goWords(ctx, cfg, goTool, vars, "tool", "dist", "list")
	if err != nil {
		return env.Build{}, err
	}
	goos, goarch, _ := strings.Cut(cfg.Target, "-")
	if !slices.Contains(platforms, goos+"/"+goarch) {
		return env.Build{}, fail("target-unsupported", "Go has no platform %s; `go tool dist list` prints them, with / for -", cfg.Target)
	}
	return env.Build{GOOS: goos, GOARCH: goarch, Tags: cfg.Tags}, nil
}

func goWords(ctx context.Context, cfg Config, goTool string, vars []string, args ...string) ([]string, error) {
	stdout, stderr, err := runIn(ctx, cfg.Root, vars, goTool, args...)
	if err != nil {
		return nil, fail("toolchain-missing", "go %s: %v: %s", strings.Join(args, " "), err, strings.TrimSpace(string(stderr)))
	}
	return strings.Fields(string(stdout)), nil
}
