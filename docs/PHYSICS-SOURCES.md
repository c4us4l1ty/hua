# Physics source register — V14

Audited and finalized 2027-01-02. D54 permits a secondary source when its dataset
and revision are pinned. The executable `Source` values are in
`crates/hua-core/src/blocks.rs`; `tools/physics-smoke.mjs` checks the values,
sigma, provenance and metadata through the real WASM ABI.

## Conventions and limits

- These are **dry, room-temperature material-class readings or summaries**, not
  measurements of a particular voxel or universal properties of every specimen.
  Moisture, texture, porosity, compaction and temperature dependence are not
  modeled by these rows. Do not use the dry sand/gravel readings as saturated
  soil values.
- For a range-only source, D54's declared convention is **sigma = half the
  published range**. This is a range convention, not a fitted statistical
  one-sigma estimate.
- The sand row instead uses rounded means and **sample SD across the 43 sample
  types** in the pinned Table 1 dataset. Those SDs describe between-sample
  variability, not instrument or replicate uncertainty. The source's five
  Australian outliers are retained; no filtering is applied.
- Table 1's abbreviated “Specific heat” heading has units
  **MJ/(m³ K)** and is therefore volumetric heat capacity `rho*c`, not mass
  specific heat. For each sample, cp is derived as `(rho*c)/rho` from the rounded
  table inputs before calculating the across-type mean and sample SD.
- `Measured` under D54 means a published reading with pinned metadata and a
  declared uncertainty; it does not mean that this project performed the
  measurement. `Derived` means a named computation from pinned inputs. Neither
  label turns an across-type summary into an instrument uncertainty.
- Emissivity and latent heats not listed below remain `Assumed` or `Unknown`; no
  uncertainty is invented for them.

All web-table revisions below were retrieved on 2027-01-02 unless an earlier
revision is shown.

## Final bulk-row audit

Values in the executable table are rounded as shown. “Original calibration”
means the pre-V14 declared game approximation, including its 10% bulk sigma;
it is not a measured uncertainty.

| Row | Quantity | Final value ± sigma | Provenance and basis |
| --- | --- | ---: | --- |
| stone / granite | density | 2700 ± 60 kg m⁻³ | `Measured`; granite 2640–2760, half-range sigma |
| stone / granite | specific heat | 790 ± 31 J kg⁻¹ K⁻¹ | `Measured`; granite 775–837, half-range sigma |
| stone / granite | conductivity | 2.5 ± 1.5 W m⁻¹ K⁻¹ | `Measured`; granite 1.2–4.2, half-range sigma |
| dirt | density | 1600 ± 160 kg m⁻³ | `Assumed`; original dry-soil game calibration restored |
| dirt | specific heat | 800 ± 80 J kg⁻¹ K⁻¹ | `Assumed`; original dry-soil game calibration restored |
| dirt | conductivity | 0.30 ± 0.15 W m⁻¹ K⁻¹ | `Measured`; dry-soil effective conductivity 0.15–0.45, half-range sigma |
| sand | density | 1468 ± 175 kg m⁻³ | `Derived`; rounded across-type mean ± sample SD of 43 dry samples |
| sand | specific heat | 796 ± 65 J kg⁻¹ K⁻¹ | `Derived`; per-sample `(rho*c)/rho`, then rounded across-type mean ± sample SD |
| sand | conductivity | 0.245 ± 0.043 W m⁻¹ K⁻¹ | `Derived`; rounded across-type mean ± sample SD of 43 dry samples |
| gravel | density | 1700 ± 170 kg m⁻³ | `Assumed`; original dry-gravel game calibration restored |
| gravel | specific heat | 800 ± 80 J kg⁻¹ K⁻¹ | `Assumed`; original dry-gravel game calibration restored |
| gravel | conductivity | 0.30 ± 0.03 W m⁻¹ K⁻¹ | `Assumed`; original dry-gravel game calibration restored |

### Pinned sources used in the executable table

- **STONE / granite:** MatMake granite, citing Cardarelli 2018 and CRC Handbook
  97th ed.; fetched 2027-01-01.
  https://matmake.com/materials-data/granite-properties.html
- **DIRT conductivity:** Chen, Fei and Narsilio, *Canadian Geotechnical Journal*,
  DOI **10.1139/cgj-2023-0465**, online 2024-10-23. The directly checked dry-soil
  effective-conductivity statement is **section 2.3.1 / Fig. 2**, not section 2.2.
  https://cdnsciencepub.com/doi/10.1139/cgj-2023-0465
- **SAND:** Campanale, Moro and Siligardi, *Scientific Reports* **15**, 8352
  (2025), DOI **10.1038/s41598-025-93054-w**, PMC11897330, Table 1. The archived
  transcription of the fields used here is `tools/sand-source.csv`; the reproducible calculation is
  `node tools/sand-summary.mjs` (`tools/sand-summary.mjs`).
  https://pmc.ncbi.nlm.nih.gov/articles/PMC11897330/

The exact, unrounded summaries computed from the archived rows are:

| Quantity | Mean | Sample SD |
| --- | ---: | ---: |
| density, kg m⁻³ | 1468.3604651162789 | 174.9841069511537 |
| cp, J kg⁻¹ K⁻¹ | 796.1714679711876 | 64.68055203792548 |
| conductivity, W m⁻¹ K⁻¹ | 0.24513953488372095 | 0.04321462571825646 |

The script uses sample SD with denominator `n - 1` and rounds density/cp to the
nearest integer and conductivity to 0.001 for the values stored in the material
row. The cp calculation deliberately uses the rounded Table 1 inputs; it is not
a claim of higher precision than the publication.

## Candidate sources deliberately not promoted

### DIRT density and cp

The Engineering ToolBox soil-bulk table is moisture/texture dependent and does
not provide a clean match for the game's dry row:
https://www.engineeringtoolbox.com/soil-rock-bulking-factor-d_1557.html.
The ORNL/ASHRAE paper gives dry-soil cp range 710–1550 J kg⁻¹ K⁻¹ and calls its
typical approximately 850 value **assumed**; it is not relabelled as a measured
850 ± 420 reading. The original DIRT density and cp calibrations therefore stay
`Assumed`, while its directly sourced dry-soil conductivity is promoted.
https://web.ornl.gov/sci/buildings/conf-archive/2013%20B12%20papers/206_Kehrer.pdf

### GRAVEL density, cp and conductivity

No candidate was close enough to justify a knowledge claim for the loose-gravel
row:

- Definecivil's page is texture-dependent and internally inconsistent, so it is
  not a clean density source:
  https://definecivil.com/how-many-yards-are-in-a-ton-of-gravel/
- The E3S candidate concerns consolidated Cretaceous rock samples, not loose
  gravel, and is not used for cp:
  https://www.e3s-conferences.org/articles/e3sconf/pdf/2018/28/e3sconf_icaeer2018_03059.pdf
- The Procedia paper's additional calorimetry tables concern **dry crushed
  aggregate fractions 0/32 and 0/63 mm**, with procedure-dependent results. They
  are not a unique loose-gravel dataset and are not used for GRAVEL:
  https://doi.org/10.1016/j.proeng.2014.12.025
- The Sensors Table 1 dry-gravel row is explicitly the authors' elaboration from
  Hillel [10], and the fetched HTML renders its min/typ/max columns incompletely.
  It is not used to infer conductivity or sigma:
  https://pmc.ncbi.nlm.nih.gov/articles/PMC4813881/

All three GRAVEL bulk values consequently return to the original `Assumed`
calibration. This is a deliberate demotion, not a claim that gravel has no
literature values.

### SAND alternative and specimen-specific readings

The Procedia original-procedure dry-sand cp readings (932, 958, 949, 937, 940,
954; published average 945) were directly audited, but are not mixed into the
43-type Campanale summary. Its dry-sand conductivity result of 0.680 ± 0.01
W m⁻¹ K⁻¹ belongs to its particular density-1677 kg m⁻³ specimen and procedure;
it is not substituted for the across-type sand row. Its crushed-aggregate rows
are not loose gravel. The earlier ET generic dry-sand conductivity range is likewise
not used when the pinned 43-sample dataset is available.

## Deliberately unpromoted cobble and glass

`COBBLE` remains the original declared basalt-class game calibration: density
2800 ± 280 kg m⁻³, cp 800 ± 80 J kg⁻¹ K⁻¹ and conductivity 2.0 ± 0.2 W m⁻¹ K⁻¹,
all `Assumed`. MatMake's basalt table is context for that class approximation,
not a cobble-specific measurement:
https://matmake.com/materials-data/basalt-properties.html.

`GLASS` remains the original declared soda-lime game calibration: density
2500 ± 250 kg m⁻³, cp 840 ± 84 J kg⁻¹ K⁻¹ and conductivity 1.0 ± 0.1 W m⁻¹ K⁻¹,
all `Assumed`. Schott TIE-31 gives broad optical/silicate-glass ranges, while
MakeItFrom's soda-lime summary gives different ranges; they are not one pinned
measurement of this row:
https://media.schott.com/api/public/content/6f5d006cf7bb4c53b472f912416fd99d and
https://www.makeitfrom.com/material-properties/Soda-Lime-Float-Glass.

## Derived fluid and atmosphere readings

The existing water and steam density/cp/conductivity readings remain `Derived`
from CoolProp 8.2.0's default `Water` EOS at their declared state points (read
2027-01-01); water vaporisation enthalpy is derived at the valley's
altitude-adjusted saturation temperature. Air density remains `Derived` from
ISA-1976 sea-level ideal gas. Source metadata is attached to those quantities.
The read-only source ABI has four slots per built-in row
(density/cp/conductivity/emissivity); the native guard checks the latent-heat
slots separately. Water/ice fusion and the other unlisted surface properties stay
`Assumed`; gas emissivity and unavailable latent values stay `Unknown`.

## Obsidian gap

There is no `OBSIDIAN` constant or material row in this checkout (`BLOCK_COUNT`
is 36), and lava's phase-change target is `STONE`. Consequently this increment
does **not** claim obsidian properties or relabel stone/glass as obsidian. Adding
an obsidian block, or changing lava cooling to produce one, requires a separate
block-id, save-compatibility, UI and gameplay decision. The roadmap's obsidian
item remains open rather than being silently completed.
