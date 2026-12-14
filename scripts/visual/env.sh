if [ -z "${PLAYWRIGHT_BROWSERS_PATH:-}" ] || [ ! -d "$PLAYWRIGHT_BROWSERS_PATH" ]; then
  PLAYWRIGHT_BROWSERS_PATH=$(ls -dt /nix/store/*-playwright-browsers 2>/dev/null | head -n1)
  [ -n "$PLAYWRIGHT_BROWSERS_PATH" ] && export PLAYWRIGHT_BROWSERS_PATH
fi

if [ -z "${PLAYWRIGHT_MODULE:-}" ] || [ ! -f "$PLAYWRIGHT_MODULE" ]; then
  PLAYWRIGHT_MODULE=$(ls -t /nix/store/*-playwright-test-*/lib/node_modules/playwright/index.js "$HOME"/.npm/_npx/*/node_modules/playwright/index.js 2>/dev/null | head -n1)
  [ -n "$PLAYWRIGHT_MODULE" ] && export PLAYWRIGHT_MODULE
fi
