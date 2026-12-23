## Tool classification

The customer's assessor decides each entry below. Quoin assigns none. The
descriptions are summaries of free public pages, not of the standards' text, and
have not been checked against a licensed copy of any standard.

### IEC 61508 off-line support tool class

| Class | Summary |
| --- | --- |
| T1 | Nothing the tool makes ends up in, or changes, the program or data that the safety system runs. An editor is an example. |
| T2 | The tool helps to test or check. A fault in it can let a defect pass unnoticed, but cannot by itself put one into the program. |
| T3 | What the tool makes becomes part of the program or its data, or changes them. A compiler is an example. |

Source: The 61508 Association, "Why tool qualification",
<https://61508.org/wp-content/uploads/2024/11/09B-IEC-61508-Why-tool-qualification_V2_cut.pdf>

| Entry | Assessor's answer |
| --- | --- |
| Use of Quoin being classified | |
| Tool class | |
| Justification | |
| Assessor and date | |

### ISO 26262 tool confidence level

Tool impact is TI1 only when, in the use being classified, a malfunction of the
tool can neither introduce a fault into the product nor leave a fault in it
undetected. In every other case it is TI2. A tool that records or checks
evidence can leave a fault undetected. Tool error detection is TD1 (high
confidence that a malfunction is prevented or detected), TD2 (medium) or TD3
(otherwise).

| Tool impact | TD1 | TD2 | TD3 |
| --- | --- | --- | --- |
| TI1 | TCL1 | TCL1 | TCL1 |
| TI2 | TCL1 | TCL2 | TCL3 |

Source: M. Wildmoser, J. Philipps, O. Slotosch, "Determining Potential Errors in
Tool Chains", <https://wwwbroy.in.tum.de/~philipps/pub/safecomp2012.pdf>

| Entry | Assessor's answer |
| --- | --- |
| Use case of Quoin being classified | |
| Tool impact | |
| Tool error detection | |
| Tool confidence level | |
| Measures taken for that level | |
| Assessor and date | |

### DO-330 tool qualification level

Criteria 1: the tool's output is part of the airborne software, so the tool could
insert an error. Criteria 2: the tool automates verification, could fail to
detect an error, and its output is used to reduce or remove other activities.
Criteria 3: the tool could fail to detect an error within its intended use.

| Criteria | Level A | Level B | Level C | Level D |
| --- | --- | --- | --- | --- |
| 1 | TQL-1 | TQL-2 | TQL-3 | TQL-4 |
| 2 | TQL-4 | TQL-4 | TQL-5 | TQL-5 |
| 3 | TQL-5 | TQL-5 | TQL-5 | TQL-5 |

Source: Rapita Systems, "DO-330", <https://www.rapitasystems.com/do-330>

| Entry | Assessor's answer |
| --- | --- |
| Use of Quoin being classified | |
| Software level | |
| Criteria | |
| Tool qualification level | |
| Justification | |
| Assessor and date | |
