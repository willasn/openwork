import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

const FADE_DISTANCE = 28;

export function useScrollFade<T extends HTMLElement>() {
  const scrollRef = useRef<T>(null);
  const fadeRef = useRef<HTMLDivElement>(null);

  const update = useCallback(() => {
    const el = scrollRef.current;
    const host = fadeRef.current;
    if (!el || !host) return;
    const top = Math.min(Math.max(el.scrollTop, 0), FADE_DISTANCE) / FADE_DISTANCE;
    const remaining = el.scrollHeight - el.scrollTop - el.clientHeight;
    const bottom = Math.min(Math.max(remaining, 0), FADE_DISTANCE) / FADE_DISTANCE;
    host.style.setProperty("--scroll-fade-top", top.toFixed(3));
    host.style.setProperty("--scroll-fade-bottom", bottom.toFixed(3));
  }, []);

  useLayoutEffect(() => {
    update();
  });

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    el.addEventListener("scroll", update, { passive: true });
    const observer = new ResizeObserver(update);
    observer.observe(el);
    if (el.firstElementChild) observer.observe(el.firstElementChild);
    return () => {
      el.removeEventListener("scroll", update);
      observer.disconnect();
    };
  }, [update]);

  return { scrollRef, fadeRef };
}
