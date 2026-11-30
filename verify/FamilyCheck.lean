import Family.Check
import Schedule
import Tutorial
import World
import Cert
import Footprint
import Specs
import Certs
import CharonDrain
import CharonFixture
import Conflict
import Exits
import Shared
import Snapshot
import Loops
import LoopLane
import Lane

/-! psync's lane instances, checked against the One (`Family`). Each lane result is stated as a
`Family.LaneInv` (or `Family.Lane`); add its name to the list once it exists, so that its
absence is an error. -/
#family_check [PsyncLoop.lane, PsyncLane.lane]
