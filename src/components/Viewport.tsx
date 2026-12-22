import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { SceneView, type SceneOptions } from "../lib/scene";

export interface ViewportHandle {
  view: () => SceneView | null;
}

/** Three.js sahnesini barındırır; sahne nesnesi ref ile dışarı verilir */
export const Viewport = forwardRef<ViewportHandle, { options: SceneOptions; onReady?: (v: SceneView) => void }>(function Viewport(
  { options, onReady },
  ref
) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<SceneView | null>(null);

  useImperativeHandle(ref, () => ({ view: () => scene.current }), []);

  useEffect(() => {
    if (!host.current) return;
    const v = new SceneView(host.current);
    v.setOptions(options);
    scene.current = v;
    onReady?.(v);
    return () => {
      v.dispose();
      scene.current = null;
    };
    // sahne bir kez kurulur
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    scene.current?.setOptions(options);
  }, [options]);

  return <div ref={host} className="viewport-bg absolute inset-0" />;
});
