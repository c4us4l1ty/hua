# Physics source register — V14/V15

Audited and finalized 2027-01-02. D54 permits a secondary source when its dataset
and revision are pinned. The executable `Source` values are in
`crates/hua-core/src/blocks.rs`; `tools/physics-smoke.mjs` checks the values,
sigma, provenance and metadata through the real WASM ABI.

## Conventions and limits

- Except where V15 explicitly declares another state (the ice-Ih reference
  point), these are **dry, room-temperature material-class readings or summaries**,
  not measurements of a particular voxel or universal properties of every specimen.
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

## V15 — organics, ice and atmosphere

The V15 decision is deliberately quantity-level. It promotes the pure ice-Ih
readings that match the row's declared state, keeps the ISA atmosphere convention,
and does not turn a species-, moisture-, texture-, or heating-value-specific table
into a measurement of a generic game row.

### Final scoped rows

Values are stored as shown; sigma is in the same unit. `Derived` ice density/cp
are EOS calculations, not claims of instrument precision. `Measured` ice
conductivity is a published table reading with a declared accuracy band.

| Row | Quantity | Final value ± sigma | Provenance and basis |
| --- | --- | ---: | --- |
| air | density | 1.225000018 ± 0 kg m⁻³ | `Derived`; ISA-1976 sea-level ideal gas, unchanged |
| air | specific heat | 1005 ± 100 J kg⁻¹ K⁻¹ | `Assumed`; original dry-air game calibration retained |
| air | conductivity | 0.026 ± 0.005 W m⁻¹ K⁻¹ | `Assumed`; original dry-air game calibration retained |
| log | density / cp / conductivity | 500 ± 50 kg m⁻³ / 1700 ± 170 J kg⁻¹ K⁻¹ / 0.15 ± 0.015 W m⁻¹ K⁻¹ | `Assumed`; pine label does not pin species, moisture or fibre direction |
| leaves | density / cp / conductivity | 400 ± 40 kg m⁻³ / 1500 ± 150 J kg⁻¹ K⁻¹ / 0.10 ± 0.010 W m⁻¹ K⁻¹ | `Assumed`; no unique generic leaf state |
| planks | density / cp / conductivity | 550 ± 55 kg m⁻³ / 1700 ± 170 J kg⁻¹ K⁻¹ / 0.15 ± 0.015 W m⁻¹ K⁻¹ | `Assumed`; pine-plank label does not pin moisture or fibre direction |
| ice / Ih | density | 916.7218325273816 ± 0.9167218325273816 kg m⁻³ | `Derived`; IAPWS R10-06(2009), 273.15 K / 0.101325 MPa; conservative 0.1% model band |
| ice / Ih | specific heat | 2096.6953332244573 ± 41.93390666448915 J kg⁻¹ K⁻¹ | `Derived`; same EOS state point; 2% combined-standard-uncertainty band |
| ice / Ih | conductivity | 2.16 ± 0.108 W m⁻¹ K⁻¹ | `Measured`; NIST/Harvey 0 °C table reading, 5% accuracy estimate |
| snow | density / cp / conductivity | 250 ± 25 kg m⁻³ / 2100 ± 210 J kg⁻¹ K⁻¹ / 0.25 ± 0.025 W m⁻¹ K⁻¹ | `Assumed`; density and texture are not matched to a snow model |

ICE and SNOW emissivity remain `Assumed` at 0.97 ± 0.05; organic emissivity remains
`Assumed` at 0.90 ± 0.05; AIR emissivity is `Unknown`. ICE/SNOW fusion remains the
shared water/ice `Assumed` value 334000 ± 1000 J kg⁻¹, and vaporisation remains
`Unknown`. V15 does not alter that shared fusion value or the phase-transition
thresholds. The density-dependent mass in an ice plateau naturally follows the
new row density; the native phase-bill regression reads it from the row rather
than retaining a stale 916.7 constant.

### Ice sources and uncertainty

- **IAPWS R10-06(2009), Revised Release on the Equation of State 2006 for H2O
  Ice Ih.** https://iapws.org/public/documents/S1atB/Ice-Rev2009.pdf
  The executable readings were calculated with Python `iapws` 1.5.5 at
  **T = 273.15 K, p = 0.101325 MPa** (the IAPWS pressure argument is MPa):
  density `916.7218325273816 kg/m³`, cp `2096.6953332244573 J/(kg K)`, with no
  warning at that point. The same calculation at 263.15 K / 0.101325 MPa gave
  density `918.1657695491112 kg/m³` and cp `2023.0979312362076 J/(kg K)`; that
  colder point was not used to promote a scalar row.
- IAPWS Table 5 reports combined standard uncertainties, not expanded
  uncertainties: cp 2% for the low-pressure near-273 K region and density
  0.02% for 268–273 K / ≤0.1 MPa (0.1% for the colder low-pressure region).
  The chosen state is just outside the literal 273 K / 0.1 MPa boundaries.
  V15 therefore declares a conservative **0.1% density model band** and the
  **2% cp band**, rather than inventing a precision or a 95% interval. These
  are model uncertainties, not measurements of a Hua voxel.
- **NIST Harvey, Properties of Ice and Supercooled Water.**
  https://tsapps.nist.gov/publication/get_pdf.cfm?pub_id=926353
  The ice-Ih table at 0 °C / 101.325 kPa gives density 0.9167 g/cm³, cp
  2.10 J/(g K), conductivity **2.16 W/(m K)**, fusion 333.4 J/g and
  sublimation 2834 J/g. V15 promotes only the conductivity reading; the
  fusion and sublimation values remain candidate evidence, not a phase-law
  change in this increment.
- **Wood, LPSC 2016 abstract 3084**, citing Slack (1980) and Andersson &
  Inaba (2005), states an estimated **5%** uncertainty for crystalline ice-Ih
  conductivity over 40–273 K:
  https://www.hou.usra.edu/meetings/enceladus2016/pdf/3084.pdf.
  Thus the stored conductivity sigma is `2.16 × 0.05 = 0.108 W/(m K)`. This
  is a cited accuracy estimate, not a fitted standard deviation. The
  underlying review is DOI **10.1039/B500373C**.
- Cuffey's chapter gives alternative temperature-dependent correlations and
  a Van Dusen snow model; they are not mixed into the NIST reading. At
  273.15 K its ice correlations evaluate to cp `2097.8743 J/(kg K)` and k
  `2.0715155 W/(m K)`; at 223.15 K they give cp `1741.7743` and k
  `2.7546226`. The Van Dusen expression
  `k = 0.021 + 4.2e-4 rho + 2.2e-9 rho^3` gives `0.0652`, `0.160375`, and
  `0.2386614 W/(m K)` at densities 100, 250, and 330 kg/m³ respectively.
  Substituting Hua's unsourced SNOW density is not a promotion basis.

### AIR: ISA retained, CoolProp recorded but not promoted

The V15 plan names an **ISA-derived** air row. CoolProp 8.2.0's default `Air`
model is a different dry-air EOS and gives a slightly different sea-level
density; mixing its density with the ISA ABI would create two contradictory
readings at the same state. V15 therefore retains the ISA density and the
existing Assumed cp/conductivity values rather than silently changing models.
The read-only `hua_standard_atmosphere` ABI remains ISA-1976.

For audit reproducibility, CoolProp 8.2.0 at 101325 Pa gave:

| T (K) | density (kg/m³) | cp (J/(kg K)) | conductivity (W/(m K)) |
| ---: | ---: | ---: | ---: |
| 288.15 | 1.225539021373505 | 1005.9997169439782 | 0.025498669217482565 |
| 273.15 | 1.2930656163292633 | 1005.6843955195747 | 0.024360475367915153 |
| 293.15 | 1.2045751824931505 | 1006.1440320870352 | 0.025873828302933142 |
| 298.15 | 1.1843184839089664 | 1006.308142514125 | 0.026246931318905948 |

These are candidate calculations, not promoted rows. The air EOS references
are Lemmon et al. (2000), DOI **10.1063/1.1285884**, and Lemmon & Jacobsen
(2004), DOI **10.1023/B:IJOT.0000022327.04529.f3**; the NIST publication page
states generally within-5% calculated viscosity/conductivity uncertainty for
air outside the critical region:
https://www.nist.gov/publications/viscosity-and-thermal-conductivity-equations-nitrogen-oxygen-argon-and-air.

### Wood, leaves, snow and fuels deliberately not promoted

- **Wood / planks:** the USDA Wood Handbook Chapter 4 defines moisture on an
  oven-dry-wood basis, gives species/state-dependent gravity, conductivity and
  cp equations, and warns that conductivity is direction-dependent.
  https://research.fs.usda.gov/download/treesearch/37428.pdf. Swedish Wood
  Table 6 gives pine/spruce density 470/440 kg/m³ at 12% moisture, cp 1650
  J/(kg K), and parallel/perpendicular conductivities 0.26/0.12 and 0.24/0.11
  W/(m K), plus calorific value 16.9 MJ/kg:
  https://www.swedishwood.com/wood-facts/about-wood/from-log-to-plank/properties-of-softwood/.
  Those values do not uniquely define Hua's LOG or PLANKS rows; no species,
  moisture, or fibre direction was invented. The clear-wood anisotropy ratios
  (longitudinal/transverse about 1.5–2.8) are in
  https://research.fs.usda.gov/download/treesearch/34534.pdf.
- **Leaves:** Jayalakshmy & Philip's seven-species table has dry-leaf density
  336–747 kg/m³, cp 1514–5174 J/(kg K), and conductivity 0.21–0.48 W/(m K),
  with different fresh-leaf ranges; it is not a generic LEAVES measurement.
  The article page is DOI **10.1007/s10765-010-0877-7**. A dry-matter cp of
  about 1500 J/(kg K) is an assumption in a leaf-trait review, not a measurement
  of Hua's canopy row:
  https://climexhandbook.w.uib.no/2019/11/03/leaf-thermal-traits/.
- **Snow:** Pomeroy's dry-snow example at density 100 kg/m³ has k 0.045 W/(m K)
  and reports fusion/sublimation values near 333 kJ/kg and 2.83 MJ/kg:
  https://www.inscc.utah.edu/~campbell/snowdynamics/reading/Pomeroy.pdf.
  Albedo is not thermal emissivity. Other density-dependent snow models are
  state-specific, so SNOW remains `Assumed` rather than receiving a circular
  conductivity derived from its own unsourced density.
- **Combustion:** NIBIO gives typical lower heating values for wood **without
  bark, leaves or needles**, dry and ash-free: softwoods 19.1 MJ/kg and
  hardwoods 18.9 MJ/kg:
  https://www.nibio.no/en/subjects/forest/use-of-wood/wood-technology-laboratory/energy-from-wood.
  The fallen-leaf study reports dry-leaf HHV average `17755 ± 1363 kJ/kg`
  (range 16046–20247), calculated LHV average about `16052 kJ/kg` (range
  13479–19120), and species-specific ash/moisture:
  https://bioresources.cnr.ncsu.edu/resources/combustion-characteristics-of-fallen-fall-leaves-from-ornamental-trees-in-city-and-forest-parks/.
  Neither is a reconciled measurement of Hua's generic fuel rows. The existing
  combustion table stays `Assumed`-class with its declared σ20% convention:
  LOG/PLANKS `1.8e7`, LEAVES/TALLGRASS/PLANT1/PLANT2 `1.7e7`, SEED `1.9e7
  J/kg`; `FIRE_FUEL_J = 6.0e5 J`. It is not relabelled as bench-measured.

The native knowledge-source guard and the real-WASM ABI check cover every
built-in row: every `Measured`/`Derived` quantity has pinned dataset/revision
metadata, assumed values have empty source slots, and the numeric 12-f64,
384-byte source-slot, and 24-i32 gameplay layouts are unchanged.

## Obsidian gap

There is no `OBSIDIAN` constant or material row in this checkout (`BLOCK_COUNT`
is 36), and lava's phase-change target is `STONE`. Consequently this increment
does **not** claim obsidian properties or relabel stone/glass as obsidian. Adding
an obsidian block, or changing lava cooling to produce one, requires a separate
block-id, save-compatibility, UI and gameplay decision. The roadmap's obsidian
item remains open rather than being silently completed.
