/** Which of the models the app runs have been downloaded. */
import { useEffect, useState } from "react";
import { api } from "./api";
import type { ModelFile } from "./bindings/ModelFile";

const size = (bytes: number) => bytes < 1e9 ? `${(bytes / 1e6).toFixed(bytes < 1e7 ? 1 : 0)} MB` : `${(bytes / 1e9).toFixed(1)} GB`;

export function Models({ folder, library }: { folder: string; library: string }) {
  const [files, setFiles] = useState<ModelFile[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** The models found to differ from the list, once the files have been read. */
  const [wrong, setWrong] = useState<string[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    setWrong(null);
    api.modelFiles().then(
      (f) => { setFiles(f); setProblem(null); },
      (e) => { setFiles(null); setProblem(String(e)); },
    );
  }, [folder, again]);

  const check = () => {
    setChecking(true);
    api.checkModels().then(setWrong, (e) => setProblem(String(e))).finally(() => setChecking(false));
  };
  const needed = files?.filter((f) => f.used_for) ?? [];
  const missing = needed.filter((f) => f.bytes == null);

  return (
    <section className="card flex flex-col gap-3 text-sm" aria-label="Models">
      <h2 className="heading">Models</h2>
      <p className="break-all text-dim">{folder.startsWith(library) ? "In the library's models folder." : `Not in this library: using the ones in ${folder}.`}</p>
      {problem && <p role="alert" className="text-warn">{problem}</p>}
      {files && (
        <>
          <p role="status" className={missing.length ? "text-warn" : ""}>
            {missing.length
              ? `${missing.length} of the ${needed.length} models the app uses ${missing.length === 1 ? "is" : "are"} missing.`
              : `All ${needed.length} models the app uses have been downloaded.`}
            {wrong && (wrong.length ? ` Not the expected file: ${wrong.join(", ")}.` : " Every file present matches the model list.")}
          </p>
          <div className="overflow-x-auto">
            <table className="w-full text-left">
              <thead className="text-dim">
                <tr><th className="py-1 pr-3 font-medium">Model</th><th className="pr-3 font-medium">Used for</th><th className="font-medium">File</th></tr>
              </thead>
              <tbody>
                {files.map((f) => (
                  <tr key={f.name} className="border-t border-line">
                    <td className="py-1 pr-3">{f.name}</td>
                    <td className="pr-3 text-dim">{f.used_for ?? "Not used by the app"}</td>
                    <td className={f.bytes == null && f.used_for ? "text-warn" : "text-dim"}>
                      {wrong?.includes(f.name) ? "✗ Different from the list"
                        : f.bytes != null ? `✓ ${size(f.bytes)}`
                        : f.name === "rally finder" ? "✗ Missing: train it (see docs/models.md)"
                        : f.downloadable ? "✗ Missing: run vball models" : "✗ Missing: has to be converted (see the README)"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
      <div className="flex flex-wrap gap-2">
        <button className="button" onClick={() => setAgain(again + 1)}>Look again</button>
        <button className="button" disabled={checking || !files} onClick={check}>{checking ? "Reading the files…" : "Check the files"}</button>
      </div>
    </section>
  );
}
