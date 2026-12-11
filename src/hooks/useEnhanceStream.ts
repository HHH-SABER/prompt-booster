import { useState, useCallback, useRef } from "react";
import { invoke, Channel } from "@tauri-apps/api/core";
import type { EnhanceMode, ModelConfig, StreamEvent } from "../types";

export function useEnhanceStream() {
  const [output, setOutput] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestIdRef = useRef(0);

  const enhance = useCallback(
    async (input: string, mode: EnhanceMode, config: ModelConfig) => {
      const trimmed = input.trim();
      if (!trimmed) return;

      const reqId = ++requestIdRef.current;
      setOutput("");
      setError(null);
      setLoading(true);

      const channel = new Channel<StreamEvent>();
      channel.onmessage = (msg) => {
        if (reqId !== requestIdRef.current) return;
        if (msg.event === "Delta") {
          setOutput((prev) => prev + msg.data);
        } else if (msg.event === "Done") {
          setLoading(false);
        } else if (msg.event === "Error") {
          setError(msg.data);
          setLoading(false);
        }
      };

      try {
        await invoke("enhance_prompt", {
          input: trimmed,
          mode,
          config,
          onEvent: channel
        });
      } catch (err) {
        if (reqId === requestIdRef.current) {
          setError(typeof err === "string" ? err : String(err));
        }
      } finally {
        if (reqId === requestIdRef.current) {
          setLoading(false);
        }
      }
    },
    []
  );

  const cancel = useCallback(() => {
    requestIdRef.current++;
    setLoading(false);
    invoke("cancel_enhance").catch(() => {});
  }, []);

  const reset = useCallback(() => {
    requestIdRef.current++;
    setOutput("");
    setError(null);
    setLoading(false);
    invoke("cancel_enhance").catch(() => {});
  }, []);

  return { output, loading, error, enhance, cancel, reset };
}
