import { createClient } from "@supabase/supabase-js";

export const SUPABASE_URL = import.meta.env.VITE_SUPABASE_URL as string;
export const SUPABASE_ANON_KEY = import.meta.env.VITE_SUPABASE_ANON_KEY as string;

export const supabase = createClient(SUPABASE_URL ?? "http://localhost:54321", SUPABASE_ANON_KEY ?? "anon", {
  auth: { persistSession: true, autoRefreshToken: true, storageKey: "testlock-auth" },
});

/** Mensaje legible a partir de un error de Edge Function. */
export async function functionError(error: unknown): Promise<string> {
  const ctx = (error as { context?: Response })?.context;
  if (ctx && typeof ctx.json === "function") {
    try {
      const body = await ctx.json();
      if (body?.message) return body.message;
    } catch {
      /* sin cuerpo */
    }
  }
  return (error as Error)?.message ?? "Error desconocido";
}
