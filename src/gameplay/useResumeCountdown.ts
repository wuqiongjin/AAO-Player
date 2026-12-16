import { useCallback, useEffect, useRef, useState } from 'react';

export type ResumeCountdownStep = 3 | 2 | 1;

export const RESUME_COUNTDOWN_BEAT_MS = 500;
export const RESUME_COUNTDOWN_TICK_GAIN = 0.72;

export interface UseResumeCountdownOptions {
  beatDurationMs?: number;
  onTick?: (step: ResumeCountdownStep) => void;
  onComplete: () => void;
}

export interface ResumeCountdownController {
  step: ResumeCountdownStep | null;
  isCountingDown: boolean;
  start: () => void;
  cancel: () => void;
}

export function useResumeCountdown(
  options: UseResumeCountdownOptions,
): ResumeCountdownController {
  const { beatDurationMs = RESUME_COUNTDOWN_BEAT_MS, onTick, onComplete } = options;
  const [step, setStep] = useState<ResumeCountdownStep | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onTickRef = useRef(onTick);
  const onCompleteRef = useRef(onComplete);

  useEffect(() => {
    onTickRef.current = onTick;
  }, [onTick]);

  useEffect(() => {
    onCompleteRef.current = onComplete;
  }, [onComplete]);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const cancel = useCallback(() => {
    clearTimer();
    setStep(null);
  }, [clearTimer]);

  const scheduleNext = useCallback(
    (current: ResumeCountdownStep) => {
      clearTimer();
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        if (current > 1) {
          const next = (current - 1) as ResumeCountdownStep;
          setStep(next);
          onTickRef.current?.(next);
          scheduleNext(next);
        } else {
          setStep(null);
          onCompleteRef.current();
        }
      }, beatDurationMs);
    },
    [beatDurationMs, clearTimer],
  );

  const start = useCallback(() => {
    clearTimer();
    setStep(3);
    onTickRef.current?.(3);
    scheduleNext(3);
  }, [clearTimer, scheduleNext]);

  useEffect(() => {
    return () => {
      clearTimer();
    };
  }, [clearTimer]);

  return {
    step,
    isCountingDown: step !== null,
    start,
    cancel,
  };
}
