import { useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import type { FlightTarget, SendFlight } from "../lib/sendFlight";

const FLIGHT_DURATION = 440;
const FLIGHT_EASING = "cubic-bezier(0.22, 1, 0.36, 1)";
const LANDING_DURATION = 150;
const LANDING_EASING = "ease-out";
const DEST_RADIUS = "16px 16px 6px 16px";

interface FlightGhostProps {
  flight: SendFlight;
  target: FlightTarget;
  onReveal: () => void;
  onDone: () => void;
}

export function FlightGhost({ flight, target, onReveal, onDone }: FlightGhostProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const callbacksRef = useRef({ onReveal, onDone });
  callbacksRef.current = { onReveal, onDone };

  const { from } = flight;
  const { bubble, content } = target;
  const finalPadding = {
    top: content.top - bubble.top,
    right: bubble.left + bubble.width - (content.left + content.width),
    bottom: bubble.top + bubble.height - (content.top + content.height),
    left: content.left - bubble.left,
  };

  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
      callbacksRef.current.onReveal();
      callbacksRef.current.onDone();
      return;
    }
    const skin = root.querySelector<HTMLElement>("[data-flight-skin]");
    const animations: Animation[] = [];
    let cancelled = false;
    let revealTimer = 0;
    let doneTimer = 0;

    animations.push(
      root.animate(
        [
          {
            left: `${from.left}px`,
            top: `${from.top}px`,
            width: `${from.width}px`,
            paddingTop: `${from.paddingTop}px`,
            paddingRight: `${from.paddingRight}px`,
            paddingBottom: `${from.paddingBottom}px`,
            paddingLeft: `${from.paddingLeft}px`,
            fontSize: `${from.fontSize}px`,
            lineHeight: `${from.lineHeight}px`,
            borderRadius: `${from.radius}px ${from.radius}px ${from.radius}px ${from.radius}px`,
          },
          {
            left: `${bubble.left}px`,
            top: `${bubble.top}px`,
            width: `${bubble.width}px`,
            paddingTop: `${finalPadding.top}px`,
            paddingRight: `${finalPadding.right}px`,
            paddingBottom: `${finalPadding.bottom}px`,
            paddingLeft: `${finalPadding.left}px`,
            fontSize: `${target.fontSize}px`,
            lineHeight: `${target.lineHeight}px`,
            borderRadius: DEST_RADIUS,
          },
        ],
        { duration: FLIGHT_DURATION, easing: FLIGHT_EASING, fill: "both" },
      ),
    );
    if (skin) {
      animations.push(
        skin.animate(
          [
            { opacity: 0, offset: 0 },
            { opacity: 0, offset: 0.14 },
            { opacity: 1, offset: 0.64 },
            { opacity: 1, offset: 1 },
          ],
          { duration: FLIGHT_DURATION, easing: "ease-out", fill: "both" },
        ),
      );
    }

    revealTimer = window.setTimeout(() => {
      if (cancelled) return;
      callbacksRef.current.onReveal();
      animations.push(
        root.animate([{ opacity: 1 }, { opacity: 0 }], {
          duration: LANDING_DURATION,
          easing: LANDING_EASING,
          fill: "forwards",
        }),
      );
      doneTimer = window.setTimeout(() => {
        if (!cancelled) callbacksRef.current.onDone();
      }, LANDING_DURATION);
    }, FLIGHT_DURATION);

    return () => {
      cancelled = true;
      window.clearTimeout(revealTimer);
      window.clearTimeout(doneTimer);
      for (const animation of animations) animation.cancel();
    };
  }, [flight, target, from, bubble, content, finalPadding.top, finalPadding.right, finalPadding.bottom, finalPadding.left]);

  return createPortal(
    <div
      ref={rootRef}
      aria-hidden="true"
      className="pointer-events-none fixed z-[90] overflow-hidden whitespace-pre-wrap break-words"
      style={{
        left: bubble.left,
        top: bubble.top,
        width: bubble.width,
        height: bubble.height,
        paddingTop: finalPadding.top,
        paddingRight: finalPadding.right,
        paddingBottom: finalPadding.bottom,
        paddingLeft: finalPadding.left,
        fontSize: target.fontSize,
        lineHeight: `${target.lineHeight}px`,
        color: target.color,
        borderRadius: DEST_RADIUS,
      }}
    >
      <div
        data-flight-skin
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 border border-brand/10 bg-brand-soft shadow-[0_1px_1px_rgba(63,109,246,0.04)]"
        style={{ borderRadius: "inherit" }}
      />
      <div className="relative">{flight.content}</div>
    </div>,
    document.body,
  );
}
