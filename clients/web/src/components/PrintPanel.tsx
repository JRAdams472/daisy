import { useState } from 'react';
import type { KernelPrintResult, PrintWorkRequest } from '../types';
import { generatePdf } from '../print/pdf';

interface PrintPanelProps {
  busy: boolean;
  error: string | null;
  includeSeamAllowance: boolean;
  onGenerate(settings: PrintWorkRequest): Promise<KernelPrintResult>;
}

export function PrintPanel({ busy, error, includeSeamAllowance, onGenerate }: PrintPanelProps) {
  const [format, setFormat] = useState<'a0' | 'a4' | 'letter'>('a4');
  const [downloadError, setDownloadError] = useState<string | null>(null);
  const [generating, setGenerating] = useState(false);

  const download = async () => {
    setGenerating(true);
    setDownloadError(null);
    try {
      const result = await onGenerate({ includeSeamAllowance, format, pack: true, printDate: new Date().toISOString().slice(0, 10) });
      const bytes = await generatePdf(result, { fileName: 'Daisy pattern' });
      const blob = new Blob([bytes.slice().buffer], { type: 'application/pdf' });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = `daisy-pattern-${format}.pdf`;
      anchor.click();
      URL.revokeObjectURL(url);
    } catch (caught) {
      setDownloadError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setGenerating(false);
    }
  };

  return (
    <section className="panel-section" aria-labelledby="print-heading">
      <h2 id="print-heading">Print</h2>
      <label className="field-label">
        Paper
        <select value={format} onChange={(event) => setFormat(event.target.value as typeof format)}>
          <option value="a0">A0 single sheet</option>
          <option value="a4">A4 tiled</option>
          <option value="letter">US Letter tiled</option>
        </select>
      </label>
      <button type="button" className="button button-primary print-button" disabled={busy || generating} onClick={() => void download()}>
        {busy || generating ? 'Preparing...' : 'Download PDF'}
      </button>
      <p className="panel-note">
        Crop marks, tile labels, a 10 mm overlap, and calibration squares are included on tiled output. Check the calibration square before cutting fabric.
      </p>
      {(error ?? downloadError) ? <div className="error-text" role="alert">{error ?? downloadError}</div> : null}
    </section>
  );
}
