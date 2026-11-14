const DELAY_MS = 400;
const EVERY_MS = 110;
const FAST_AFTER = 6;
const FAST_FACTOR = 4;

/**
 * What a held pointer on a stepper button does: one step at once, repeats after a delay, four times faster after a few repeats.
 * A press that ends in a click must not step twice, so `click` skips the click that follows a press.
 */
export class StepHold {
  private apply: (dir: 1 | -1, factor: number) => void = () => {};
  private delay: ReturnType<typeof setTimeout> | undefined;
  private every: ReturnType<typeof setInterval> | undefined;
  private pressed = false;

  /** What one step does; set again whenever the value or its limits change. */
  use(apply: (dir: 1 | -1, factor: number) => void) {
    this.apply = apply;
  }

  press(dir: 1 | -1) {
    this.stop();
    this.pressed = true;
    this.apply(dir, 1);
    let repeats = 0;
    this.delay = setTimeout(() => {
      this.every = setInterval(() => this.apply(dir, ++repeats > FAST_AFTER ? FAST_FACTOR : 1), EVERY_MS);
    }, DELAY_MS);
  }

  release() {
    this.stop();
  }

  cancel() {
    this.stop();
    this.pressed = false;
  }

  click(dir: 1 | -1) {
    if (this.pressed) this.pressed = false;
    else this.apply(dir, 1);
  }

  stop() {
    clearTimeout(this.delay);
    clearInterval(this.every);
  }
}
