# IEEE C37.118.2 Reference Materials

The following documents are useful for understanding the IEEE C37.118.2 protocol
and this codebase. They are not bundled in this repository due to licensing restrictions.

## Primary Standard

- **IEEE Std C37.118.2-2024** — *IEEE Standard for Synchrophasor Data Transfer for Power Systems*
  Available from [IEEE SA](https://standards.ieee.org/ieee/C37.118.2/7077/) |
  [IEEE Xplore](https://ieeexplore.ieee.org/document/10794635)

## Overview Papers

- **An Overview of the IEEE Standard C37.118.2 — Synchrophasor Data Transfer for Power Systems**
  Martin, Brunello, Adamiak et al., IEEE Transactions on Smart Grid, Vol. 5, No. 4, 2014.
  [IEEE Xplore](https://ieeexplore.ieee.org/document/6839218) |
  [PDF (TAMU)](https://kezunovic.engr.tamu.edu/wp-content/uploads/sites/282/2023/04/An_Overview_of_the_IEEE_Standard_C37.118.2Synchrophasor_Data_Transfer_for_Power_Systems.pdf)

## Other References

- **PMU-PRO IEEE C37.118.2 Guide** — SATEC practical implementation guide for PMU protocol developers.
  [PDF](https://www.satec-global.com/wp-content/uploads/2024/10/PMU-PRO-IEEE-C37.118.2-Guide.pdf)

- **EPG Synchrophasor Data File Format (CSV)** — Documentation for the CSV export format
  used by the LBNL microPMU event library.
  [PDF (NASPI)](https://www.naspi.org/sites/default/files/reference_documents/epg_synchrophasor_data_file_format_csv_0.pdf)

- `crc16_ccitt_reference.html` — CRC-16 reference page (bundled).
  **Note**: This page documents the CCITT variant (init=0x0000). The IEEE C37.118.2 standard
  uses CRC-16/IBM-3740 (poly=0x1021, init=0xFFFF). Test vector: `"123456789"` → `0x29B1`.

- `pypmu_frame_reference.py` — Reference implementation from the
  [pypmu](https://github.com/iicsys/pypmu) project (BSD-3 licensed, bundled for reference).

- `lbnl_pmu_event_library_README.md` — Documentation for the LBNL PMU Event Library
  submodule at `vendor/pmu_event_library/`.
