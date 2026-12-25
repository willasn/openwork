import type { MessageMode } from "./messageMode";

export interface SendFlightSource {
  left: number;
  top: number;
  width: number;
  paddingTop: number;
  paddingRight: number;
  paddingBottom: number;
  paddingLeft: number;
  fontSize: number;
  lineHeight: number;
  radius: number;
}

export interface SendFlight {
  id: number;
  sessionId: string | null;
  matchContent: string;
  content: string;
  mode: MessageMode | null;
  from: SendFlightSource;
}

export interface FlightTarget {
  bubble: { left: number; top: number; width: number; height: number };
  content: { left: number; top: number; width: number; height: number };
  fontSize: number;
  lineHeight: number;
  color: string;
}

let flightSeq = 0;

export function captureSendFlight(
  textarea: HTMLTextAreaElement | null,
  options: {
    sessionId: string | null;
    matchContent: string;
    content: string;
    mode: MessageMode | null;
    radius: number;
  },
): SendFlight | null {
  if (!textarea || typeof window === "undefined") return null;
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return null;
  const rect = textarea.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return null;
  const style = window.getComputedStyle(textarea);
  const fontSize = Number.parseFloat(style.fontSize) || 14;
  const lineHeight = Number.parseFloat(style.lineHeight) || fontSize * 1.65;
  return {
    id: ++flightSeq,
    sessionId: options.sessionId,
    matchContent: options.matchContent,
    content: options.content,
    mode: options.mode,
    from: {
      left: rect.left,
      top: rect.top,
      width: rect.width,
      paddingTop: Number.parseFloat(style.paddingTop) || 0,
      paddingRight: Number.parseFloat(style.paddingRight) || 0,
      paddingBottom: Number.parseFloat(style.paddingBottom) || 0,
      paddingLeft: Number.parseFloat(style.paddingLeft) || 0,
      fontSize,
      lineHeight,
      radius: options.radius,
    },
  };
}
