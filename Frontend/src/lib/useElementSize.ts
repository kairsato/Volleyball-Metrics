import { useEffect, useState } from "react";

export interface ElementSize {
  width: number;
  height: number;
}

// Tracks an element's content-box size as it changes (window resize, a
// sibling above it growing, a scrollbar appearing). Takes the element itself
// rather than a ref object - a ref's .current is still null when an effect
// runs for something that only mounts after some data loads, so a caller
// hands over its element through a callback ref + state instead, and this
// re-subscribes the moment that element actually exists.
export function useElementSize(element: HTMLElement | null): ElementSize {
  const [size, setSize] = useState<ElementSize>({ width: 0, height: 0 });

  useEffect(() => {
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      // Rounded so sub-pixel jitter from fractional layout doesn't re-render
      // on every observation.
      setSize((prev) =>
        prev.width === Math.round(width) && prev.height === Math.round(height)
          ? prev
          : { width: Math.round(width), height: Math.round(height) },
      );
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [element]);

  return size;
}
