import Family.Check
import FamilyTest.ChipText.Bad
/-! A ChipText discharge with sorry: must fail. -/
def tBad : Family.Lane := tLane bad
#family_check [tBad]
