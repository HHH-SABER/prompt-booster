import { useState, useCallback, useRef } from "react";
import { invoke, Channel } from "@tauri-apps/api/core";
import type {
  EnhanceMode,
  ModelConfig,
  OutputLanguage,
  StreamEvent
} from "../types";

export type StreamAction = "idle" | "enhance" | "translate";

export function useEnhanceStream() {
  const [output, setOutput] = useState("");
  const [loading, setLoading] = useState(false);
  const [activeAction, setActiveAction] = useState<StreamAction>("idle");
  const [error, setError] = useState<string | null>(null);
  const [prevOutput, setPrevOutput] = useState<string | null>(null);
  const requestIdRef = useRef(0);
  const outputRef = useRef(output);
  outputRef.current = output;

  const enhance = useCallback(
    async (
      input: string,
      mode: EnhanceMode,
      config: ModelConfig,
      outputLang?: OutputLanguage
    ) => {
      const trimmed = input.trim();
      if (!trimmed) return;

      const reqId = ++requestIdRef.current;
      setPrevOutput(null);
      setOutput("");
      setError(null);
      setActiveAction("enhance");
      setLoading(true);

      const channel = new Channel<StreamEvent>();
      channel.onmessage = (msg) => {
        if (reqId !== requestIdRef.current) return;
        if (msg.event === "Delta") {
          setOutput((prev) => prev + msg.data);
        } else if (msg.event === "Done") {
          setLoading(false);
          setActiveAction("idle");
        } else if (msg.event === "Error") {
          setError(msg.data);
          setLoading(false);
          setActiveAction("idle");
        }
      };

      try {
        await invoke("enhance_prompt", {
          input: trimmed,
          mode,
          config,
          outputLang: outputLang ?? config.output_lang ?? "auto",
          onEvent: channel
        });
      } catch (err) {
        if (reqId === requestIdRef.current) {
          setError(typeof err === "string" ? err : String(err));
        }
      } finally {
        if (reqId === requestIdRef.current) {
          setLoading(false);
          setActiveAction("idle");
        }
      }
    },
    []
  );

  const translateOutput = useCallback(
    async (targetLang: "en" | "zh", config: ModelConfig) => {
      const current = outputRef.current;
      const trimmed = current.trim();
      if (!trimmed) return;

      const reqId = ++requestIdRef.current;
      setPrevOutput(current);
      setOutput("");
      setError(null);
      setActiveAction("translate");
      setLoading(true);

      const channel = new Channel<StreamEvent>();
      channel.onmessage = (msg) => {
        if (reqId !== requestIdRef.current) return;
        if (msg.event === "Delta") {
          setOutput((prev) => prev + msg.data);
        } else if (msg.event === "Done") {
          setLoading(false);
          setActiveAction("idle");
        } else if (msg.event === "Error") {
          setError(msg.data);
          setLoading(false);
          setActiveAction("idle");
        }
      };

      try {
        await invoke("translate_text", {
          text: trimmed,
          targetLang,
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
          setActiveAction("idle");
        }
      }
    },
    []
  );

  const restoreOutput = useCallback(() => {
    setPrevOutput((prev) => {
      if (prev === null) return null;
      setOutput(prev);
      setError(null);
      return null;
    });
  }, []);

  const cancel = useCallback(() => {
    requestIdRef.current++;
    setLoading(false);
    setActiveAction("idle");
    invoke("cancel_enhance").catch(() => {});
  }, []);

  const reset = useCallback(() => {
    requestIdRef.current++;
    setOutput("");
    setPrevOutput(null);
    setError(null);
    setLoading(false);
    setActiveAction("idle");
    invoke("cancel_enhance").catch(() => {});
  }, []);

  return {
    output,
    loading,
    activeAction,
    error,
    prevOutput,
    enhance,
    translateOutput,
    restoreOutput,
    cancel,
    reset
  };
}
