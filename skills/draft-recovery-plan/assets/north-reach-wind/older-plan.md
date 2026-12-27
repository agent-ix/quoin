# North Reach Wind recovery notes

Fictional material for practicing client intake. Review the notes as an earlier plan. The current service is ASSET-CONTROL. The team is TEAM-CONDITION, Condition monitoring, owned by ORG-NORTH-REACH, North Reach Wind.

## Systems

| ID | Title | Kind | Location | Depends on | Runs on | Owning unit | Owner's criticality |
|---|---|---|---|---|---|---|---|
| ASSET-CLUSTER | Control cluster | environment | North Reach site | | | TEAM-CONDITION | |
| ASSET-SIGNING | Signing material | system | North Reach site | | | TEAM-CONDITION | |
| ASSET-RECORDS | Control records | dataset | North Reach site | ASSET-SIGNING | ASSET-CLUSTER | TEAM-CONDITION | |
| ASSET-CONTROL | Control service | service | North Reach site | ASSET-SIGNING; ASSET-RECORDS | ASSET-CLUSTER | TEAM-CONDITION | high |
| ASSET-TURBINES | Turbine connection service | system | North Reach site | ASSET-CONTROL | | TEAM-CONDITION | |

## Backup settings

BACKUP-CONTROL covers ASSET-CONTROL every 480 minutes. Copies are held for 14 days in recovery storage at the secondary site. The key reference is KEY-CONTROL-ARCHIVE. The referenced key is held in the Condition monitoring vault.

## Old appendix

The previous site desk kept a blue card in its drawer. This note gives no purpose for the card or connection to a recovery step.
