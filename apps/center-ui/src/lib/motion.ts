/**
 * Physics-based interruptible spring engine matching `crates/anim/src/spring.rs`.
 * Sub-stepped semi-implicit Euler (`<= 1/240s`) with instant snap under reduced motion.
 */

export interface SpringSpec {
  readonly stiffness: number;
  readonly damping: number;
  readonly precision?: number;
}

/** Press compression, focus, toggle thumb (`k=480, c=34`). */
export const SPRING_FAST: SpringSpec = { stiffness: 480, damping: 34, precision: 0.05 };

/** FLIP gliding active rail indicator, segmented thumb, drawers (`k=320, c=31`). */
export const SPRING_SPATIAL: SpringSpec = { stiffness: 320, damping: 31, precision: 0.08 };

/** View transitions, banners, image reveal (`k=240, c=28`). */
export const SPRING_SOFT: SpringSpec = { stiffness: 240, damping: 28, precision: 0.1 };

export function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

export interface SpringController {
  setTarget(next: number, instant?: boolean): void;
  getValue(): number;
  destroy(): void;
}

/**
 * Drives a single numeric value (e.g., FLIP Y offset in px) through a real damped harmonic spring.
 * Mid-flight `setTarget()` calls preserve instantaneous velocity with zero stutter or reset.
 */
export function createSpring(
  initial: number,
  spec: SpringSpec,
  onUpdate: (value: number) => void,
  isReduced?: () => boolean,
): SpringController {
  let value = initial;
  let target = initial;
  let velocity = 0;
  let rafId = 0;
  let lastTs = 0;
  const eps = spec.precision ?? 0.08;

  const stop = () => {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
    lastTs = 0;
  };

  const tick = (ts: number) => {
    rafId = 0;
    const rawDt = lastTs === 0 ? 1 / 120 : Math.min((ts - lastTs) / 1000, 0.05);
    lastTs = ts;

    const maxStep = 1 / 240;
    const steps = Math.max(1, Math.ceil(rawDt / maxStep));
    const dt = rawDt / steps;

    for (let i = 0; i < steps; i++) {
      const displacement = value - target;
      const accel = -spec.stiffness * displacement - spec.damping * velocity;
      velocity += accel * dt;
      value += velocity * dt;
    }

    if (Math.abs(value - target) <= eps && Math.abs(velocity) <= eps * 10) {
      value = target;
      velocity = 0;
      lastTs = 0;
      onUpdate(value);
      return;
    }

    onUpdate(value);
    rafId = requestAnimationFrame(tick);
  };

  return {
    setTarget(next: number, instant = false) {
      target = next;
      if (instant || prefersReducedMotion() || isReduced?.()) {
        stop();
        value = next;
        velocity = 0;
        onUpdate(value);
        return;
      }
      if (!rafId) {
        lastTs = 0;
        rafId = requestAnimationFrame(tick);
      }
    },
    getValue: () => value,
    destroy: stop,
  };
}
