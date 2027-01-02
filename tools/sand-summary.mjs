// Reproduce the V14 sand summaries from the archived Table 1 transcription.
// Source: Campanale, Moro & Siligardi, Scientific Reports 15, 8352 (2025),
// DOI 10.1038/s41598-025-93054-w, PMC11897330, Table 1.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const mean = (values) => values.reduce((sum, value) => sum + value, 0) / values.length;
const sampleSd = (values) => {
  const average = mean(values);
  return Math.sqrt(values.reduce((sum, value) => sum + (value - average) ** 2, 0) / (values.length - 1));
};
const rounded = (value, digits) => Number(value.toFixed(digits));

export function sandSummary() {
  const lines = readFileSync(new URL('./sand-source.csv', import.meta.url), 'utf8').trim().split('\n');
  const rows = lines.slice(1).map((line) => {
    const [sample, location, density, conductivity, volumetricHeat] = line.split(',');
    return {
      sample: Number(sample),
      location,
      density: Number(density),
      conductivity: Number(conductivity),
      volumetricHeat: Number(volumetricHeat),
    };
  });
  if (rows.length !== 43 || rows.some((row) => !Number.isFinite(row.density) || row.density <= 0 ||
    !Number.isFinite(row.conductivity) || !Number.isFinite(row.volumetricHeat))) {
    throw new Error('sand-source.csv must contain 43 valid Table 1 rows');
  }

  const density = rows.map((row) => row.density);
  const conductivity = rows.map((row) => row.conductivity);
  // Table 1's "Specific heat" column is volumetric heat capacity rho*c in
  // MJ/(m^3 K). Derive cp for each sample before taking the population summary.
  const cp = rows.map((row) => row.volumetricHeat * 1e6 / row.density);
  const summary = (values, digits) => ({
    value: rounded(mean(values), digits),
    sigma: rounded(sampleSd(values), digits),
    exactValue: mean(values),
    exactSigma: sampleSd(values),
  });
  return {
    count: rows.length,
    density: summary(density, 0),
    cp: summary(cp, 0),
    conductivity: summary(conductivity, 3),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const summary = sandSummary();
  for (const quantity of ['density', 'cp', 'conductivity']) {
    const item = summary[quantity];
    console.log(`${quantity}: n=${summary.count} rounded=${item.value} ± ${item.sigma}; exact=${item.exactValue} ± ${item.exactSigma}`);
  }
}
